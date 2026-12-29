//! IoT Scanner - Network discovery lintas-protokol:
//! TCP port scan port IoT populer + fingerprint ringan, BACnet/IP Who-Is, dan SSDP/UPnP.

use serde::Serialize;
use std::net::SocketAddr;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, UdpSocket};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio::time::timeout;

/// Di Windows, balasan ICMP "port unreachable" muncul sebagai error recv (WSAECONNRESET 10054)
/// pada socket UDP. Itu berasal dari satu host saja, jadi penerimaan harus dilanjutkan.
pub(crate) fn is_udp_reset(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::ConnectionReset
}

const IOT_PORTS: &[(u16, &str)] = &[
    (80, "HTTP"),
    (102, "Siemens S7comm"),
    (443, "HTTPS"),
    (502, "Modbus TCP"),
    (1880, "Node-RED"),
    (1883, "MQTT"),
    (2404, "IEC 60870-5-104"),
    (4840, "OPC UA"),
    (4841, "OPC UA (alt)"),
    (5672, "AMQP"),
    (8080, "HTTP (alt)"),
    (8443, "HTTPS (alt)"),
    (8883, "MQTT over TLS"),
    (20000, "DNP3"),
    (44818, "EtherNet/IP"),
];

#[derive(Serialize, Clone, Debug)]
pub struct ServiceHit {
    pub host: String,
    pub port: u16,
    pub service: String,
    pub detail: String,
    pub verified: bool, // true = protokol terkonfirmasi lewat probe, false = tebakan dari nomor port
}

fn port_label(p: u16) -> String {
    IOT_PORTS.iter().find(|x| x.0 == p).map(|x| x.1.to_string()).unwrap_or_else(|| "TCP".into())
}

/// MQTT 3.1.1 CONNECT anonim, baca CONNACK. Return (diterima, kode).
async fn mqtt_probe_raw(host: &str, port: u16, tmo: Duration) -> Option<(bool, u8)> {
    let mut s = timeout(tmo, TcpStream::connect(format!("{host}:{port}"))).await.ok()?.ok()?;
    let id = b"iot-scanner";
    let mut var = vec![0x00, 0x04, b'M', b'Q', b'T', b'T', 0x04, 0x02, 0x00, 0x1E];
    var.extend_from_slice(&(id.len() as u16).to_be_bytes());
    var.extend_from_slice(id);
    let mut pkt = vec![0x10, var.len() as u8];
    pkt.extend(var);
    s.write_all(&pkt).await.ok()?;
    let mut r = [0u8; 4];
    timeout(tmo, s.read_exact(&mut r)).await.ok()?.ok()?;
    let _ = s.write_all(&[0xE0, 0x00]).await;
    if r[0] == 0x20 && r[1] == 0x02 {
        Some((r[3] == 0, r[3]))
    } else {
        None
    }
}

fn title_of(html: &str) -> String {
    // ASCII saja: to_lowercase() bisa mengubah panjang byte sehingga indeksnya tidak cocok lagi.
    let l = html.to_ascii_lowercase();
    match (l.find("<title>"), l.find("</title>")) {
        (Some(a), Some(b)) if b > a + 7 => html[a + 7..b].trim().chars().take(80).collect(),
        _ => String::new(),
    }
}

/// Satu client untuk semua probe: membuat client TLS baru per port mahal, terutama di Windows.
/// Proxy sistem dilewati karena targetnya perangkat di jaringan lokal.
static PROBE_CLIENT: LazyLock<Option<reqwest::Client>> = LazyLock::new(|| {
    reqwest::Client::builder()
        .danger_accept_invalid_certs(true)
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .pool_max_idle_per_host(0)
        .build()
        .ok()
});

async fn http_fingerprint(host: &str, port: u16, tls: bool, tmo: Duration) -> Option<String> {
    let c = PROBE_CLIENT.as_ref()?;
    let url = format!("{}://{host}:{port}/", if tls { "https" } else { "http" });
    let mut r = c.get(&url).timeout(tmo * 2).send().await.ok()?;
    let status = r.status().as_u16();
    let server = r.headers().get("server").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let mut body = Vec::new();
    while body.len() < 16 * 1024 {
        match r.chunk().await {
            Ok(Some(c)) => body.extend_from_slice(&c),
            _ => break,
        }
    }
    let title = title_of(&String::from_utf8_lossy(&body));
    let mut d = format!("HTTP {status}");
    if !server.is_empty() {
        d += &format!(" | Server: {server}");
    }
    if !title.is_empty() {
        d += &format!(" | {title}");
    }
    Some(d)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Probe {
    Http,
    Https,
    OpcUa,
    Mqtt,
    Modbus,
    Amqp,
}

/// Urutan probe: protokol yang lazim di port tersebut dicoba lebih dulu,
/// lalu probe generik lain. Hasil ditentukan oleh isi respons, bukan nomor port.
fn probe_order(port: u16) -> Vec<Probe> {
    use Probe::*;
    let hint: &[Probe] = match port {
        80 | 1880 | 8080 | 8000 | 8081 | 8088 => &[Http],
        443 | 8443 => &[Https],
        4840 | 4841 | 48010 | 48020 => &[OpcUa],
        1883 => &[Mqtt],
        502 | 503 | 5020 => &[Modbus],
        5672 => &[Amqp],
        _ => &[],
    };
    let mut out: Vec<Probe> = hint.to_vec();
    for p in [Http, OpcUa, Mqtt, Modbus] {
        if !out.contains(&p) {
            out.push(p);
        }
    }
    out
}

/// OPC UA binary: kirim Hello (HELF), server menjawab Acknowledge (ACKF) atau Error (ERRF).
async fn opcua_hello(host: &str, port: u16, tmo: Duration) -> bool {
    let Ok(Ok(mut s)) = timeout(tmo, TcpStream::connect(format!("{host}:{port}"))).await else {
        return false;
    };
    let url = format!("opc.tcp://{host}:{port}");
    let mut body = Vec::new();
    for v in [0u32, 65535, 65535, 0, 0] {
        body.extend_from_slice(&v.to_le_bytes());
    }
    body.extend_from_slice(&(url.len() as i32).to_le_bytes());
    body.extend_from_slice(url.as_bytes());
    let mut msg = b"HELF".to_vec();
    msg.extend_from_slice(&((8 + body.len()) as u32).to_le_bytes());
    msg.extend(body);
    if s.write_all(&msg).await.is_err() {
        return false;
    }
    let mut r = [0u8; 4];
    matches!(timeout(tmo, s.read_exact(&mut r)).await, Ok(Ok(_))) && (&r == b"ACKF" || &r == b"ERRF")
}

/// AMQP 0-9-1: kirim protocol header, broker membalas Connection.Start atau header "AMQP".
async fn amqp_probe(host: &str, port: u16, tmo: Duration) -> bool {
    let Ok(Ok(mut s)) = timeout(tmo, TcpStream::connect(format!("{host}:{port}"))).await else {
        return false;
    };
    if s.write_all(b"AMQP\x00\x00\x09\x01").await.is_err() {
        return false;
    }
    let mut r = [0u8; 4];
    if !matches!(timeout(tmo, s.read_exact(&mut r)).await, Ok(Ok(_))) {
        return false;
    }
    &r == b"AMQP" || r[0] == 0x01 // 0x01 = frame METHOD (Connection.Start)
}

async fn run_probe(p: Probe, host: &str, port: u16, tmo: Duration) -> Option<(String, String)> {
    match p {
        Probe::Http | Probe::Https => {
            let d = http_fingerprint(host, port, p == Probe::Https, tmo).await?;
            let name = if port == 1880 && d.contains("Node-RED") {
                "Node-RED"
            } else if p == Probe::Https {
                "HTTPS"
            } else {
                "HTTP"
            };
            Some((name.into(), d))
        }
        Probe::OpcUa => {
            if !opcua_hello(host, port, tmo).await {
                return None;
            }
            let url = format!("opc.tcp://{host}:{port}");
            let d = match timeout(Duration::from_secs(6), crate::opc::discover(&url)).await {
                Ok(Ok(eps)) => format!("{} endpoint ditemukan", eps.len()),
                _ => "Merespons OPC UA Hello, GetEndpoints gagal".into(),
            };
            Some(("OPC UA".into(), d))
        }
        Probe::Mqtt => match mqtt_probe_raw(host, port, tmo).await? {
            (true, _) => Some(("MQTT".into(), "Broker MQTT, koneksi ANONIM DITERIMA".into())),
            (false, c) => Some(("MQTT".into(), format!("Broker MQTT, anonim ditolak (kode {c})"))),
        },
        Probe::Modbus => {
            let h = crate::modbus::probe_modbus(host, port, 1, 1, tmo).await?;
            let u = h.units.first()?;
            let id = u.device_id.iter().map(|(_, v)| v.clone()).collect::<Vec<_>>().join(" ");
            let mut d = format!("Unit 1: {}", u.status);
            if !id.is_empty() {
                d += &format!(" | {id}");
            }
            Some(("Modbus TCP".into(), d))
        }
        Probe::Amqp => amqp_probe(host, port, tmo)
            .await
            .then(|| ("AMQP".into(), "Broker AMQP 0-9-1 merespons".into())),
    }
}

async fn fingerprint(host: &str, port: u16, tmo: Duration) -> ServiceHit {
    for p in probe_order(port) {
        if let Some((service, detail)) = run_probe(p, host, port, tmo).await {
            return ServiceHit { host: host.into(), port, service, detail, verified: true };
        }
    }
    ServiceHit {
        host: host.into(),
        port,
        service: port_label(port),
        detail: "Port terbuka, protokol tidak teridentifikasi (label dari nomor port)".into(),
        verified: false,
    }
}

/// Kunci urut host: IP diurutkan secara numerik (.2 sebelum .10), hostname setelahnya.
pub(crate) fn host_key(host: &str) -> (bool, u32, String) {
    match host.parse::<std::net::Ipv4Addr>() {
        Ok(ip) => (false, ip.into(), String::new()),
        Err(_) => (true, 0, host.to_string()),
    }
}

/// Percobaan koneksi TCP serentak. Port tertutup/terfilter hanya menunggu timeout, jadi murah.
const CONNECT_LIMIT: usize = 256;
/// Identifikasi protokol serentak (membuka beberapa koneksi dan bisa makan beberapa detik).
const PROBE_LIMIT: usize = 64;

/// Scan TCP: cari port terbuka, lalu jalankan `probe` untuk tiap port yang terbuka.
/// Slot koneksi dilepas sebelum probe, sehingga perangkat lambat tidak menahan sisa scan.
/// Urutannya per port lalu per host, supaya satu perangkat tidak menerima banyak koneksi sekaligus.
pub(crate) async fn scan_tcp<T, F, Fut>(hosts: Vec<String>, ports: &[u16], tmo: Duration, probe: F) -> Vec<T>
where
    T: Send + 'static,
    F: Fn(String, u16) -> Fut + Clone + Send + 'static,
    Fut: Future<Output = T> + Send,
{
    let connects = Arc::new(Semaphore::new(CONNECT_LIMIT));
    let probes = Arc::new(Semaphore::new(PROBE_LIMIT));
    let mut tasks = JoinSet::new();
    for &port in ports {
        for host in &hosts {
            let (connects, probes, host, probe) = (connects.clone(), probes.clone(), host.clone(), probe.clone());
            tasks.spawn(async move {
                let slot = connects.acquire_owned().await.ok()?;
                let open = matches!(timeout(tmo, TcpStream::connect((host.as_str(), port))).await, Ok(Ok(_)));
                drop(slot);
                if !open {
                    return None;
                }
                let _slot = probes.acquire_owned().await.ok()?;
                Some(probe(host, port).await)
            });
        }
    }
    let mut out = Vec::new();
    while let Some(r) = tasks.join_next().await {
        if let Ok(Some(hit)) = r {
            out.push(hit);
        }
    }
    out
}

#[tauri::command]
pub async fn iot_scan(target: String, ports: Vec<u16>, connect_timeout_ms: u64) -> Result<Vec<ServiceHit>, String> {
    let hosts = crate::opc::expand_hosts(&target)?;
    let ports: Vec<u16> = if ports.is_empty() { IOT_PORTS.iter().map(|p| p.0).collect() } else { ports };
    let tmo = Duration::from_millis(connect_timeout_ms.clamp(200, 5000));
    let mut out = scan_tcp(hosts, &ports, tmo, move |host, port| async move { fingerprint(&host, port, tmo).await }).await;
    out.sort_by_cached_key(|h| (host_key(&h.host), h.port));
    Ok(out)
}

// ---------------------------------------------------------------- BACnet/IP

#[derive(Serialize, Clone, Debug)]
pub struct BacnetDevice {
    pub address: String,
    pub device_instance: u32,
    pub max_apdu: u32,
    pub segmentation: String,
    pub vendor_id: u32,
}

fn bacnet_tag(d: &[u8], i: usize) -> Option<(u8, u32, usize)> {
    let b = *d.get(i)?;
    let (tag, len) = (b >> 4, (b & 7) as usize);
    if len > 4 {
        return None;
    }
    let v = d.get(i + 1..i + 1 + len)?.iter().fold(0u32, |a, x| a << 8 | *x as u32);
    Some((tag, v, i + 1 + len))
}

fn parse_iam(d: &[u8]) -> Option<(u32, u32, String, u32)> {
    if d.len() < 8 || d[0] != 0x81 {
        return None;
    }
    let mut i = if d[1] == 0x04 { 10 } else { 4 };
    let ctrl = *d.get(i + 1)?;
    if ctrl & 0x80 != 0 {
        return None;
    }
    i += 2;
    if ctrl & 0x20 != 0 {
        i += 3 + *d.get(i + 2)? as usize;
    }
    if ctrl & 0x08 != 0 {
        i += 3 + *d.get(i + 2)? as usize;
    }
    if ctrl & 0x20 != 0 {
        i += 1;
    }
    if *d.get(i)? != 0x10 || *d.get(i + 1)? != 0x00 {
        return None;
    }
    i += 2;
    if *d.get(i)? != 0xC4 {
        return None;
    }
    let oid = u32::from_be_bytes([*d.get(i + 1)?, *d.get(i + 2)?, *d.get(i + 3)?, *d.get(i + 4)?]);
    if oid >> 22 != 8 {
        return None;
    }
    i += 5;
    let (_, max_apdu, n) = bacnet_tag(d, i)?;
    let (_, seg, n) = bacnet_tag(d, n)?;
    let (_, vendor, _) = bacnet_tag(d, n)?;
    let seg = match seg {
        0 => "both",
        1 => "transmit",
        2 => "receive",
        _ => "none",
    };
    Some((oid & 0x3F_FFFF, max_apdu, seg.to_string(), vendor))
}

#[tauri::command]
pub async fn bacnet_whois(target: String, port: u16, timeout_ms: u64) -> Result<Vec<BacnetDevice>, String> {
    let target = target.trim().to_string();
    let broadcast = target.ends_with(".255");
    let sock = match UdpSocket::bind("0.0.0.0:47808").await {
        Ok(s) => s,
        Err(_) => UdpSocket::bind("0.0.0.0:0").await.map_err(|e| e.to_string())?,
    };
    sock.set_broadcast(true).map_err(|e| e.to_string())?;
    let pkt: Vec<u8> = if broadcast {
        vec![0x81, 0x0B, 0x00, 0x0C, 0x01, 0x20, 0xFF, 0xFF, 0x00, 0xFF, 0x10, 0x08]
    } else {
        vec![0x81, 0x0A, 0x00, 0x08, 0x01, 0x00, 0x10, 0x08]
    };
    let dest: SocketAddr = format!("{target}:{}", if port == 0 { 47808 } else { port })
        .parse()
        .map_err(|_| "Alamat tidak valid. Gunakan IP perangkat atau alamat broadcast (mis. 192.168.1.255).".to_string())?;
    sock.send_to(&pkt, dest).await.map_err(|e| format!("Gagal mengirim: {e}"))?;

    let deadline = Instant::now() + Duration::from_millis(timeout_ms.clamp(500, 10_000));
    let mut buf = [0u8; 1500];
    let mut out: Vec<BacnetDevice> = Vec::new();
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        match timeout(left, sock.recv_from(&mut buf)).await {
            Ok(Ok((n, from))) => {
                if let Some((inst, apdu, seg, vendor)) = parse_iam(&buf[..n]) {
                    let address = from.to_string();
                    if !out.iter().any(|x| x.address == address && x.device_instance == inst) {
                        out.push(BacnetDevice { address, device_instance: inst, max_apdu: apdu, segmentation: seg, vendor_id: vendor });
                    }
                }
            }
            Ok(Err(e)) if is_udp_reset(&e) => continue,
            _ => break,
        }
    }
    Ok(out)
}

// --------------------------------------------------------------- SSDP / UPnP

#[derive(Serialize, Clone, Debug)]
pub struct SsdpDevice {
    pub address: String,
    pub server: String,
    pub location: String,
    pub st: String,
    pub usn: String,
}

#[tauri::command]
pub async fn ssdp_discover(timeout_ms: u64) -> Result<Vec<SsdpDevice>, String> {
    let sock = UdpSocket::bind("0.0.0.0:0").await.map_err(|e| e.to_string())?;
    let _ = sock.set_multicast_ttl_v4(2);
    let msg = "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: ssdp:all\r\n\r\n";
    sock.send_to(msg.as_bytes(), "239.255.255.250:1900")
        .await
        .map_err(|e| format!("Gagal mengirim M-SEARCH: {e}"))?;
    let deadline = Instant::now() + Duration::from_millis(timeout_ms.clamp(1000, 10_000));
    let mut buf = [0u8; 2048];
    let mut out: Vec<SsdpDevice> = Vec::new();
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        match timeout(left, sock.recv_from(&mut buf)).await {
            Ok(Ok((n, from))) => {
                let text = String::from_utf8_lossy(&buf[..n]).to_string();
                let get = |k: &str| {
                    text.lines()
                        .find_map(|l| {
                            let (a, b) = l.split_once(':')?;
                            a.trim().eq_ignore_ascii_case(k).then(|| b.trim().to_string())
                        })
                        .unwrap_or_default()
                };
                let d = SsdpDevice { address: from.ip().to_string(), server: get("server"), location: get("location"), st: get("st"), usn: get("usn") };
                if !out.iter().any(|x| x.address == d.address && x.usn == d.usn) {
                    out.push(d);
                }
            }
            Ok(Err(e)) if is_udp_reset(&e) => continue,
            _ => break,
        }
    }
    out.sort_by(|a, b| a.address.cmp(&b.address));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_non_ascii_tidak_panic() {
        // 'İ' menjadi lebih panjang saat di-lowercase; dulu membuat indeks meleset dan panic.
        assert_eq!(title_of("İİİ<TITLE>Gerät é</TITLE>"), "Gerät é");
        assert_eq!(title_of("tanpa judul"), "");
    }

    #[test]
    fn urutan_host_numerik() {
        let mut v = vec!["plc.local", "10.0.0.10", "10.0.0.2"];
        v.sort_by_cached_key(|h| host_key(h));
        assert_eq!(v, ["10.0.0.2", "10.0.0.10", "plc.local"]);
    }

    #[test]
    fn iam_parse() {
        // BVLC unicast, NPDU, I-Am: device 1234, max APDU 1476, no segmentation, vendor 260
        let mut p = vec![0x81, 0x0A, 0x00, 0x14, 0x01, 0x00, 0x10, 0x00, 0xC4];
        p.extend_from_slice(&((8u32 << 22) | 1234).to_be_bytes());
        p.extend_from_slice(&[0x22, 0x05, 0xC4, 0x91, 0x03, 0x22, 0x01, 0x04]);
        let (inst, apdu, seg, vendor) = parse_iam(&p).unwrap();
        assert_eq!((inst, apdu, seg.as_str(), vendor), (1234, 1476, "none", 260));
    }
}
