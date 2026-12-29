//! IoT Scanner - Network discovery lintas-protokol:
//! TCP port scan port IoT populer + fingerprint ringan, BACnet/IP Who-Is, dan SSDP/UPnP.

use serde::Serialize;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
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
    (5007, "Mitsubishi MELSOFT"),
    (5008, "Mitsubishi MELSOFT"),
    (5010, "Mitsubishi MC Protocol"),
    (5562, "Mitsubishi MELSOFT"),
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
    Melsec,
    EnIp,
}

/// Urutan probe: protokol yang lazim di port tersebut dicoba lebih dulu,
/// lalu probe generik lain. Hasil ditentukan oleh isi respons, bukan nomor port.
fn probe_order(port: u16) -> Vec<Probe> {
    use Probe::*;
    let hint: &[Probe] = match port {
        80 | 1880 | 8080 | 8000 | 8081 | 8088 | 8099 => &[Http],
        443 | 8443 => &[Https],
        4840 | 4841 | 48010 | 48020 => &[OpcUa],
        1883 => &[Mqtt],
        502 | 503 | 5020 => &[Modbus],
        5672 => &[Amqp],
        44818 => &[EnIp],
        102 | 2404 | 8883 | 20000 => &[], // protokol lain yang sudah dikenal dari nomor port
        // Port lain: di jaringan OT kemungkinan besar PLC, dan nomor port MC Protocol bebas diatur.
        // Perintah baca yang sah dicoba dulu supaya PLC tidak menerima data HTTP/MQTT yang asing.
        _ => &[Melsec],
    };
    let mut out: Vec<Probe> = hint.to_vec();
    for p in [Http, OpcUa, Mqtt, Modbus, Melsec] {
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

/// Port TCP bawaan MELSOFT (GX Works) di PLC Mitsubishi. Port ini TIDAK dikirimi data apa pun:
/// CPU seri Q lama bisa hang bila menerima byte tertentu di port 5007 (CVE-2019-6535).
fn melsoft_port(port: u16) -> Option<&'static str> {
    match port {
        5007 | 5008 => Some("iQ-R / Q / L"),
        5562 => Some("iQ-F (FX5)"),
        _ => None,
    }
}

/// Frame MC Protocol yang dicoba. Semuanya hanya membaca nama model CPU.
/// Jangan pernah mengirim 1E 13h/14h atau 3E 1001h/1002h: itu remote RUN/STOP.
#[derive(Clone, Copy, PartialEq, Debug)]
enum McFrame {
    /// Frame 1E (FX3U-ENET, seri A), perintah 15h "PLC model name read".
    E1Bin,
    E1Ascii,
    /// Frame 3E / SLMP (FX5, Q, L, iQ-R), perintah 0101h "Read Type Name".
    E3Bin,
    E3Ascii,
}

impl McFrame {
    fn request(self) -> &'static [u8] {
        match self {
            McFrame::E1Bin => &[0x15, 0xFF, 0x0A, 0x00], // command, PC No., timer (x250 ms)
            McFrame::E1Ascii => b"15FF000A",
            McFrame::E3Bin => &[
                0x50, 0x00, 0x00, 0xFF, 0xFF, 0x03, 0x00, // subheader, network, PC, module I/O, station
                0x06, 0x00, 0x04, 0x00, // panjang data, timer
                0x01, 0x01, 0x00, 0x00, // command 0101, subcommand 0000
            ],
            McFrame::E3Ascii => b"500000FF03FF00000C000401010000",
        }
    }
}

fn mc_1e_model(code: u8) -> String {
    match code {
        0xF3 => "FX3U / FX3UC".into(),
        0xF4 => "FX3G".into(),
        c => format!("kode model {c:02X}h"),
    }
}

fn mc_3e_detail(end: u16, name: &[u8]) -> String {
    let name: String = name.iter().map(|b| *b as char).filter(|c| c.is_ascii_graphic() || *c == ' ').collect();
    match (end, name.trim()) {
        (0, "") => "CPU merespons tanpa nama model".into(),
        (0, n) => format!("CPU: {n}"),
        (e, _) => format!("PLC merespons kode error {e:04X}h"),
    }
}

/// Baca jawaban PLC. Ok(None) = jawabannya bukan MC Protocol, Err = koneksi putus atau diam.
async fn mc_reply(s: &mut (impl AsyncRead + Unpin), f: McFrame) -> std::io::Result<Option<String>> {
    let hex = |b: &[u8]| std::str::from_utf8(b).ok().and_then(|t| u16::from_str_radix(t, 16).ok());
    match f {
        McFrame::E1Bin | McFrame::E1Ascii => {
            // jawaban: 95h, complete code, lalu kode model + 00h bila complete code 00h
            let w = if f == McFrame::E1Bin { 1 } else { 2 };
            let val = |b: &[u8]| if w == 1 { Some(b[0] as u16) } else { hex(b) };
            let mut b = [0u8; 4];
            s.read_exact(&mut b[..2 * w]).await?;
            let (sub, end) = (val(&b[..w]), val(&b[w..2 * w]));
            if sub != Some(0x95) {
                return Ok(None);
            }
            match end {
                Some(0) => {
                    s.read_exact(&mut b[..2 * w]).await?;
                    Ok(match (val(&b[..w]), val(&b[w..2 * w])) {
                        (Some(c), Some(0)) => Some(format!("CPU: {}", mc_1e_model(c as u8))),
                        _ => None,
                    })
                }
                Some(e @ 0x50..=0x60) => Ok(Some(format!("PLC merespons kode error {e:02X}h"))),
                _ => Ok(None),
            }
        }
        McFrame::E3Bin => {
            let mut h = [0u8; 11];
            s.read_exact(&mut h).await?;
            if h[..2] != [0xD0, 0x00] || h[3..7] != [0xFF, 0xFF, 0x03, 0x00] {
                return Ok(None);
            }
            let (len, end) = (u16::from_le_bytes([h[7], h[8]]), u16::from_le_bytes([h[9], h[10]]));
            let mut name = [0u8; 16];
            if end == 0 && len >= 18 {
                s.read_exact(&mut name).await?;
            }
            Ok(Some(mc_3e_detail(end, &name)))
        }
        McFrame::E3Ascii => {
            let mut h = [0u8; 22];
            s.read_exact(&mut h).await?;
            let (Some(len), Some(end), b"D000") = (hex(&h[14..18]), hex(&h[18..22]), &h[..4]) else {
                return Ok(None);
            };
            let mut name = [0u8; 16];
            if end == 0 && len >= 20 {
                s.read_exact(&mut name).await?;
            }
            Ok(Some(mc_3e_detail(end, &name)))
        }
    }
}

/// Satu port MC Protocol biasanya hanya menerima satu koneksi, dan koneksi dari pemeriksaan
/// sebelumnya mungkin belum dilepas PLC. Koneksi yang ditolak atau diputus dicoba lagi sebentar.
async fn mc_try(host: &str, port: u16, tmo: Duration, f: McFrame) -> Option<String> {
    for _ in 0..4 {
        if let Ok(Ok(mut s)) = timeout(tmo, TcpStream::connect((host, port))).await {
            if s.write_all(f.request()).await.is_ok() {
                match timeout(tmo, mc_reply(&mut s, f)).await {
                    Ok(Ok(r)) => return r,
                    Ok(Err(_)) => {} // diputus: ulangi
                    Err(_) => return None,
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    None
}

const MC_FRAMES: [(McFrame, &str); 4] = [
    (McFrame::E1Bin, "Frame 1E biner"),
    (McFrame::E3Bin, "Frame 3E (SLMP) biner"),
    (McFrame::E1Ascii, "Frame 1E ASCII"),
    (McFrame::E3Ascii, "Frame 3E (SLMP) ASCII"),
];
const MC_SERVICE: &str = "Mitsubishi MC Protocol";

/// Nama model sudah terbaca. Seri Q bisa menjawab 1E hanya dengan kode angka atau error;
/// dalam kasus itu frame berikutnya tetap dicoba untuk mendapatkan nama lengkapnya.
fn mc_named(detail: &str) -> bool {
    detail.starts_with("CPU: ") && !detail.contains("kode model")
}

/// PLC menjawab di akhir siklus scan program, jadi batas waktunya tidak boleh terlalu pendek.
fn mc_timeout(tmo: Duration) -> Duration {
    tmo.max(Duration::from_millis(1000))
}

async fn melsec_probe(host: &str, port: u16, tmo: Duration) -> Option<(String, String)> {
    let mut best = None;
    for (f, frame) in MC_FRAMES {
        if let Some(d) = mc_try(host, port, mc_timeout(tmo), f).await {
            let hit = Some((MC_SERVICE.to_string(), format!("{d} | {frame}")));
            if mc_named(&d) {
                return hit;
            }
            best = best.or(hit);
        }
    }
    best
}

/// Port yang juga dicoba lewat UDP: port bebas saja. Port sistem MELSOFT (5006-5008, 5549-5569)
/// dan port milik protokol lain tidak dikirimi data.
fn mc_udp_port(port: u16) -> bool {
    probe_order(port).first() == Some(&Probe::Melsec) && !matches!(port, 5006..=5008 | 5549..=5569)
}

/// MC Protocol lewat UDP. Satu socket untuk semua target: tiap frame dikirim ke semuanya lalu
/// jawaban dikumpulkan bersama, sehingga lama scan tidak bergantung pada jumlah alamat.
async fn melsec_udp(hosts: &[String], ports: &[u16], tmo: Duration) -> Vec<ServiceHit> {
    let ports: Vec<u16> = ports.iter().copied().filter(|p| mc_udp_port(*p)).collect();
    let mut targets: HashMap<SocketAddr, String> = HashMap::new();
    for h in hosts {
        let ip = match h.parse::<std::net::IpAddr>() {
            Ok(ip) => Some(ip),
            Err(_) if ports.is_empty() => None,
            Err(_) => tokio::net::lookup_host((h.as_str(), 0)).await.ok().and_then(|mut a| a.find(|a| a.is_ipv4())).map(|a| a.ip()),
        };
        if let Some(ip) = ip.filter(|ip| ip.is_ipv4()) {
            targets.extend(ports.iter().map(|p| (SocketAddr::new(ip, *p), h.clone())));
        }
    }
    let mut found: HashMap<SocketAddr, (String, bool)> = HashMap::new();
    let Ok(sock) = UdpSocket::bind("0.0.0.0:0").await else { return Vec::new() };
    let mut buf = [0u8; 2048];
    for (f, frame) in MC_FRAMES {
        let mut waiting = 0;
        for addr in targets.keys().filter(|a| !found.get(a).is_some_and(|x| x.1)) {
            // di Windows, error dari host lain bisa muncul saat mengirim: ulangi sekali
            if sock.send_to(f.request(), addr).await.is_err() {
                let _ = sock.send_to(f.request(), addr).await;
            }
            waiting += 1;
            if waiting % 64 == 0 {
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        }
        let deadline = Instant::now() + mc_timeout(tmo);
        while waiting > 0 {
            let left = deadline.saturating_duration_since(Instant::now());
            match timeout(left, sock.recv_from(&mut buf)).await {
                Ok(Ok((n, from))) if targets.contains_key(&from) => {
                    if let Ok(Some(d)) = mc_reply(&mut &buf[..n], f).await {
                        let named = mc_named(&d);
                        if named || !found.contains_key(&from) {
                            found.insert(from, (format!("{d} | {frame} | UDP"), named));
                        }
                        waiting -= 1;
                    }
                }
                Ok(Ok(_)) => {}
                Ok(Err(e)) if is_udp_reset(&e) => {}
                _ => break,
            }
        }
    }
    found
        .into_iter()
        .map(|(a, (detail, _))| ServiceHit {
            host: targets[&a].clone(),
            port: a.port(),
            service: MC_SERVICE.into(),
            detail,
            verified: true,
        })
        .collect()
}

/// EtherNet/IP List Identity (63h): membaca vendor dan nama produk tanpa membuka sesi.
fn parse_enip(d: &[u8]) -> Option<String> {
    let u16le = |i: usize| Some(u16::from_le_bytes([*d.get(i)?, *d.get(i + 1)?]));
    if u16le(0)? != 0x63 || u16le(26)? != 0x0C {
        return None;
    }
    let vendor = match u16le(48)? {
        1 => "Rockwell Automation / Allen-Bradley".to_string(),
        47 => "Omron".to_string(),
        161 => "Mitsubishi Electric".to_string(),
        v => format!("Vendor ID {v}"),
    };
    let n = *d.get(62)? as usize;
    let name: String = d.get(63..63 + n)?.iter().map(|b| *b as char).filter(|c| c.is_ascii_graphic() || *c == ' ').collect();
    Some(format!("{vendor} | {} | rev {}.{}", name.trim(), d[54], d[55]))
}

async fn enip_probe(host: &str, port: u16, tmo: Duration) -> Option<String> {
    let mut s = timeout(tmo, TcpStream::connect((host, port))).await.ok()?.ok()?;
    let mut req = [0u8; 24];
    req[0] = 0x63;
    s.write_all(&req).await.ok()?;
    let mut d = vec![0u8; 24];
    timeout(tmo, s.read_exact(&mut d)).await.ok()?.ok()?;
    let len = u16::from_le_bytes([d[2], d[3]]) as usize;
    if d[0] != 0x63 || d[1] != 0 || len > 1024 {
        return None;
    }
    d.resize(24 + len, 0);
    timeout(tmo, s.read_exact(&mut d[24..])).await.ok()?.ok()?;
    parse_enip(&d)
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
        Probe::Melsec => melsec_probe(host, port, tmo).await,
        Probe::EnIp => enip_probe(host, port, tmo).await.map(|d| ("EtherNet/IP".into(), d)),
    }
}

async fn fingerprint(host: &str, port: u16, tmo: Duration) -> ServiceHit {
    if let Some(series) = melsoft_port(port) {
        return ServiceHit {
            host: host.into(),
            port,
            service: port_label(port),
            detail: format!("Port MELSOFT PLC Mitsubishi {series}, dikenali dari nomor port (tidak dikirimi data). Buka port MC Protocol / SLMP untuk membaca model CPU"),
            verified: false,
        };
    }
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
    let udp = melsec_udp(&hosts, &ports, tmo);
    let tcp = scan_tcp(hosts.clone(), &ports, tmo, move |host, port| async move { fingerprint(&host, port, tmo).await });
    let (mut out, udp) = tokio::join!(tcp, udp);
    out.extend(udp);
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

    /// PLC Mitsubishi tiruan: satu koneksi per waktu, hanya menjawab request yang persis benar.
    /// Mengembalikan port dan semua data yang diterima.
    async fn fake_plc(want: McFrame, reply: &[u8]) -> (u16, Arc<std::sync::Mutex<Vec<Vec<u8>>>>) {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        let (seen, reply) = (Arc::new(std::sync::Mutex::new(Vec::new())), reply.to_vec());
        let log = seen.clone();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                let mut b = [0u8; 512];
                while let Ok(n @ 1..) = s.read(&mut b).await {
                    log.lock().unwrap().push(b[..n].to_vec());
                    if &b[..n] == want.request() {
                        let _ = s.write_all(&reply).await;
                    }
                }
            }
        });
        (port, seen)
    }

    const TMO: Duration = Duration::from_millis(300);

    async fn mc(want: McFrame, reply: &[u8]) -> Option<String> {
        let (port, _) = fake_plc(want, reply).await;
        melsec_probe("127.0.0.1", port, TMO).await.map(|r| r.1)
    }

    #[tokio::test]
    async fn fx3u_enet_frame_1e() {
        // contoh jawaban dari manual FX3U-ENET (JY997D18101) bagian 9.4.3
        let (port, seen) = fake_plc(McFrame::E1Bin, &[0x95, 0x00, 0xF3, 0x00]).await;
        let hits = iot_scan("127.0.0.1".into(), vec![port], 300).await.unwrap();
        assert!(hits[0].verified && hits[0].service == "Mitsubishi MC Protocol", "{hits:?}");
        assert_eq!(hits[0].detail, "CPU: FX3U / FX3UC | Frame 1E biner");
        // PLC hanya menerima perintah baca model, tidak ada data lain
        assert_eq!(*seen.lock().unwrap(), vec![vec![0x15, 0xFF, 0x0A, 0x00]]);

        assert_eq!(mc(McFrame::E1Ascii, b"9500F400").await.unwrap(), "CPU: FX3G | Frame 1E ASCII");
        assert_eq!(mc(McFrame::E1Bin, &[0x95, 0x5B, 0x10, 0x00]).await.unwrap(), "PLC merespons kode error 5Bh | Frame 1E biner");
    }

    #[tokio::test]
    async fn slmp_frame_3e() {
        let mut r = vec![0xD0, 0x00, 0x00, 0xFF, 0xFF, 0x03, 0x00, 0x14, 0x00, 0x00, 0x00];
        r.extend_from_slice(b"FX5U-32MT/ES    \x21\x4A");
        assert_eq!(mc(McFrame::E3Bin, &r).await.unwrap(), "CPU: FX5U-32MT/ES | Frame 3E (SLMP) biner");
        let r = b"D00000FF03FF0000180000Q03UDVCPU       0366";
        assert_eq!(mc(McFrame::E3Ascii, r).await.unwrap(), "CPU: Q03UDVCPU | Frame 3E (SLMP) ASCII");
        let r = [0xD0, 0x00, 0x00, 0xFF, 0xFF, 0x03, 0x00, 0x0B, 0x00, 0x59, 0xC0, 0, 0xFF, 0xFF, 3, 0, 1, 1, 0, 0];
        assert_eq!(mc(McFrame::E3Bin, &r).await.unwrap(), "PLC merespons kode error C059h | Frame 3E (SLMP) biner");
    }

    /// Seri Q menerima 1E (jawaban hanya kode angka) dan 3E (nama lengkap): nama lengkap yang dipakai.
    #[tokio::test]
    async fn seri_q_memakai_nama_lengkap() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            while let Ok((mut s, _)) = l.accept().await {
                let mut b = [0u8; 64];
                while let Ok(n @ 1..) = s.read(&mut b).await {
                    let r: Vec<u8> = match b[0] {
                        0x15 => vec![0x95, 0x00, 0xA4, 0x00],
                        0x50 if n == 15 => [&[0xD0, 0, 0, 0xFF, 0xFF, 3, 0, 0x14, 0, 0, 0][..], b"Q06UDEHCPU      \x6C\x02"].concat(),
                        _ => continue,
                    };
                    let _ = s.write_all(&r).await;
                }
            }
        });
        let d = melsec_probe("127.0.0.1", port, TMO).await.unwrap().1;
        assert_eq!(d, "CPU: Q06UDEHCPU | Frame 3E (SLMP) biner");
        assert_eq!(mc(McFrame::E1Bin, &[0x95, 0x00, 0xA4, 0x00]).await.unwrap(), "CPU: kode model A4h | Frame 1E biner");
    }

    #[tokio::test]
    async fn mc_protocol_lewat_udp() {
        async fn plc(want: McFrame, reply: &'static [u8]) -> u16 {
            let s = UdpSocket::bind("127.0.0.1:0").await.unwrap();
            let port = s.local_addr().unwrap().port();
            tokio::spawn(async move {
                let mut b = [0u8; 256];
                loop {
                    // Windows: abaikan reset dari socket scanner yang sudah ditutup
                    let Ok((n, from)) = s.recv_from(&mut b).await else { continue };
                    if &b[..n] == want.request() {
                        let _ = s.send_to(reply, from).await;
                    }
                }
            });
            port
        }
        let fx3 = plc(McFrame::E1Bin, &[0x95, 0x00, 0xF3, 0x00]).await;
        let q = plc(McFrame::E3Ascii, b"D00000FF03FF0000180000R04CPU          4800").await;
        let hits = iot_scan("127.0.0.1".into(), vec![fx3, q], 300).await.unwrap();
        let at = |p: u16| hits.iter().find(|h| h.port == p).map(|h| (h.verified, h.detail.as_str()));
        assert_eq!(at(fx3), Some((true, "CPU: FX3U / FX3UC | Frame 1E biner | UDP")));
        assert_eq!(at(q), Some((true, "CPU: R04CPU | Frame 3E (SLMP) ASCII | UDP")));
        for p in [5006, 5007, 5008, 5562, 5565, 102, 502, 4840, 20000, 44818] {
            assert!(!mc_udp_port(p), "port {p} tidak boleh dikirimi UDP");
        }
    }

    #[tokio::test]
    async fn ethernet_ip_list_identity() {
        let name = b"FX5-ENET/IP";
        let mut item = vec![1, 0]; // versi enkapsulasi
        item.extend([0u8; 16]); // alamat socket
        item.extend([161, 0, 12, 0, 0x10, 0, 1, 2, 0, 0, 0x78, 0x56, 0x34, 0x12, name.len() as u8]);
        item.extend(name);
        item.push(3);
        let mut r = vec![0u8; 24];
        (r[0], r[2]) = (0x63, item.len() as u8 + 6);
        r.extend([1, 0, 0x0C, 0, item.len() as u8, 0]);
        r.extend(item);
        assert_eq!(parse_enip(&r).unwrap(), "Mitsubishi Electric | FX5-ENET/IP | rev 1.2");
        for n in 0..r.len() - 1 {
            assert!(parse_enip(&r[..n]).is_none(), "data terpotong di {n}");
        }

        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut s, _) = l.accept().await.unwrap();
            let mut b = [0u8; 24];
            s.read_exact(&mut b).await.unwrap();
            assert_eq!((b[0], &b[1..]), (0x63, &[0u8; 23][..]));
            s.write_all(&r).await.unwrap();
        });
        let (service, detail) = run_probe(Probe::EnIp, "127.0.0.1", port, TMO).await.unwrap();
        assert_eq!((service.as_str(), detail.contains("Mitsubishi Electric")), ("EtherNet/IP", true));
        assert_eq!(probe_order(44818)[0], Probe::EnIp);
    }

    #[tokio::test]
    async fn layanan_lain_bukan_mc_protocol() {
        // layanan yang menggema data, dan pengaman: tidak ada perintah RUN/STOP atau tulis
        for f in [McFrame::E1Bin, McFrame::E3Bin] {
            assert!(mc(f, f.request()).await.is_none());
        }
        assert_eq!(McFrame::E1Bin.request()[0], 0x15);
        assert_eq!(&McFrame::E1Ascii.request()[..2], b"15");
        assert_eq!(&McFrame::E3Bin.request()[11..], [0x01, 0x01, 0x00, 0x00]);
        assert_eq!(&McFrame::E3Ascii.request()[22..], b"01010000");
    }

    #[tokio::test]
    async fn port_melsoft_tidak_dikirimi_data() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:5562").await.unwrap();
        let seen = tokio::spawn(async move {
            let (mut s, _) = l.accept().await.unwrap();
            let n = s.read(&mut [0u8; 64]).await.unwrap_or(0);
            // setelah pemeriksaan port, tidak boleh ada koneksi susulan
            (n, timeout(Duration::from_millis(400), l.accept()).await.is_ok())
        });
        let hits = iot_scan("127.0.0.1".into(), vec![5562], 300).await.unwrap();
        assert_eq!(hits.len(), 1);
        assert!(!hits[0].verified && hits[0].service == "Mitsubishi MELSOFT" && hits[0].detail.contains("FX5"));
        assert_eq!(seen.await.unwrap(), (0, false));
    }
}
