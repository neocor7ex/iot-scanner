//! IoT Scanner - CoAP client (RFC 7252) via UDP: request, resource discovery
//! (/.well-known/core, mendukung Block2), dan multicast discovery.

use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;
use tokio::time::timeout;

const OPT_URI_PATH: u16 = 11;
const OPT_CONTENT_FORMAT: u16 = 12;
const OPT_URI_QUERY: u16 = 15;
const OPT_BLOCK2: u16 = 23;

#[derive(Debug, Clone)]
struct CoapMsg {
    mtype: u8,
    code: u8,
    mid: u16,
    token: Vec<u8>,
    options: Vec<(u16, Vec<u8>)>,
    payload: Vec<u8>,
}

fn nib(v: usize) -> (u8, Vec<u8>) {
    if v < 13 {
        (v as u8, vec![])
    } else if v < 269 {
        (13, vec![(v - 13) as u8])
    } else {
        (14, ((v - 269) as u16).to_be_bytes().to_vec())
    }
}

fn encode(m: &CoapMsg) -> Vec<u8> {
    let mut v = vec![0x40 | (m.mtype << 4) | m.token.len() as u8, m.code];
    v.extend_from_slice(&m.mid.to_be_bytes());
    v.extend_from_slice(&m.token);
    let mut opts = m.options.clone();
    opts.sort_by_key(|o| o.0);
    let mut prev = 0u16;
    for (num, val) in opts {
        let (dn, de) = nib((num - prev) as usize);
        let (ln, le) = nib(val.len());
        v.push(dn << 4 | ln);
        v.extend(de);
        v.extend(le);
        v.extend(val);
        prev = num;
    }
    if !m.payload.is_empty() {
        v.push(0xFF);
        v.extend_from_slice(&m.payload);
    }
    v
}

fn decode(d: &[u8]) -> Option<CoapMsg> {
    if d.len() < 4 || d[0] >> 6 != 1 {
        return None;
    }
    let tkl = (d[0] & 0x0F) as usize;
    if tkl > 8 || d.len() < 4 + tkl {
        return None;
    }
    let mut m = CoapMsg {
        mtype: (d[0] >> 4) & 3,
        code: d[1],
        mid: u16::from_be_bytes([d[2], d[3]]),
        token: d[4..4 + tkl].to_vec(),
        options: vec![],
        payload: vec![],
    };
    let mut i = 4 + tkl;
    let mut num = 0u16;
    while i < d.len() {
        if d[i] == 0xFF {
            m.payload = d[i + 1..].to_vec();
            break;
        }
        let (mut delta, mut len) = ((d[i] >> 4) as usize, (d[i] & 0x0F) as usize);
        i += 1;
        for x in [&mut delta, &mut len] {
            match *x {
                13 => {
                    *x = *d.get(i)? as usize + 13;
                    i += 1;
                }
                14 => {
                    *x = u16::from_be_bytes([*d.get(i)?, *d.get(i + 1)?]) as usize + 269;
                    i += 2;
                }
                15 => return None,
                _ => {}
            }
        }
        num = num.checked_add(delta as u16)?;
        m.options.push((num, d.get(i..i + len)?.to_vec()));
        i += len;
    }
    Some(m)
}

fn code_str(code: u8) -> String {
    let (c, d) = (code >> 5, code & 0x1F);
    let name = match (c, d) {
        (0, 0) => "Empty",
        (2, 1) => "Created",
        (2, 2) => "Deleted",
        (2, 3) => "Valid",
        (2, 4) => "Changed",
        (2, 5) => "Content",
        (4, 0) => "Bad Request",
        (4, 1) => "Unauthorized",
        (4, 2) => "Bad Option",
        (4, 3) => "Forbidden",
        (4, 4) => "Not Found",
        (4, 5) => "Method Not Allowed",
        (4, 6) => "Not Acceptable",
        (5, 0) => "Internal Server Error",
        (5, 1) => "Not Implemented",
        (5, 2) => "Bad Gateway",
        (5, 3) => "Service Unavailable",
        (5, 4) => "Gateway Timeout",
        _ => "",
    };
    format!("{c}.{d:02} {name}").trim().to_string()
}

fn cf_name(v: &[u8]) -> String {
    let n = v.iter().fold(0u32, |a, b| a << 8 | *b as u32);
    match n {
        0 => "text/plain",
        40 => "application/link-format",
        41 => "application/xml",
        42 => "application/octet-stream",
        47 => "application/exi",
        50 => "application/json",
        60 => "application/cbor",
        _ => return format!("content-format {n}"),
    }
    .to_string()
}

fn path_options(path: &str, query: &str) -> Vec<(u16, Vec<u8>)> {
    let mut o: Vec<(u16, Vec<u8>)> = path
        .split('/')
        .filter(|s| !s.is_empty())
        .map(|s| (OPT_URI_PATH, s.as_bytes().to_vec()))
        .collect();
    for q in query.split('&').filter(|s| !s.is_empty()) {
        o.push((OPT_URI_QUERY, q.as_bytes().to_vec()));
    }
    o
}

fn new_ids() -> (u16, Vec<u8>) {
    use rand::Rng;
    let mut r = rand::thread_rng();
    (r.gen_range(0..=u16::MAX), vec![r.gen_range(0..=255u8), r.gen_range(0..=255u8)])
}

async fn socket_to(host: &str, port: u16) -> Result<UdpSocket, String> {
    let sock = UdpSocket::bind("0.0.0.0:0").await.map_err(|e| e.to_string())?;
    sock.connect(format!("{host}:{port}"))
        .await
        .map_err(|e| format!("Alamat tidak valid / tidak dapat di-resolve: {e}"))?;
    Ok(sock)
}

/// Kirim request CON dan tunggu respons yang cocok (token). Retransmit 1x.
async fn exchange(sock: &UdpSocket, req: &CoapMsg, tmo: Duration) -> Result<CoapMsg, String> {
    let bytes = encode(req);
    let mut buf = [0u8; 2048];
    for _attempt in 0..2 {
        sock.send(&bytes).await.map_err(|e| e.to_string())?;
        let deadline = Instant::now() + tmo;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            let n = match timeout(left, sock.recv(&mut buf)).await {
                Ok(Ok(n)) => n,
                Ok(Err(e)) if crate::discovery::is_udp_reset(&e) => {
                    return Err("Tidak ada layanan CoAP di alamat/port tersebut (port UDP tertutup).".into())
                }
                Ok(Err(e)) => return Err(format!("Gagal menerima: {e}")),
                Err(_) => break,
            };
            let Some(m) = decode(&buf[..n]) else { continue };
            if m.mtype == 3 && m.mid == req.mid {
                return Err("Server menolak pesan (RST).".into());
            }
            if m.code == 0 && m.mtype == 2 {
                continue; // empty ACK, respons terpisah menyusul
            }
            if m.token != req.token {
                continue;
            }
            if m.mtype == 0 {
                let ack = CoapMsg { mtype: 2, code: 0, mid: m.mid, token: vec![], options: vec![], payload: vec![] };
                let _ = sock.send(&encode(&ack)).await;
            }
            return Ok(m);
        }
    }
    Err("Timeout: tidak ada respons CoAP.".into())
}

fn method_code(m: &str) -> Result<u8, String> {
    Ok(match m.to_uppercase().as_str() {
        "GET" => 1,
        "POST" => 2,
        "PUT" => 3,
        "DELETE" => 4,
        o => return Err(format!("Method tidak didukung: {o}")),
    })
}

#[derive(Deserialize, Debug)]
pub struct CoapParams {
    pub host: String,
    pub port: u16,
    pub method: String,
    pub path: String,
    pub query: String,
    pub payload: String,
    pub timeout_ms: u64,
}

#[derive(Serialize, Debug)]
pub struct CoapResponse {
    pub code: String,
    pub success: bool,
    pub content_format: String,
    pub payload: String,
    pub payload_hex: String,
    pub size_bytes: usize,
    pub duration_ms: u64,
}

fn render_payload(p: &[u8]) -> String {
    match std::str::from_utf8(p) {
        Ok(s) if !s.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')) => s.to_string(),
        _ => String::new(),
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().take(512).map(|x| format!("{x:02X}")).collect::<Vec<_>>().join(" ")
}

#[tauri::command]
pub async fn coap_request(params: CoapParams) -> Result<CoapResponse, String> {
    let sock = socket_to(&params.host, params.port).await?;
    let (mid, token) = new_ids();
    let req = CoapMsg {
        mtype: 0,
        code: method_code(&params.method)?,
        mid,
        token,
        options: path_options(&params.path, &params.query),
        payload: params.payload.into_bytes(),
    };
    let start = Instant::now();
    let r = exchange(&sock, &req, Duration::from_millis(params.timeout_ms.clamp(300, 15_000))).await?;
    let cf = r.options.iter().find(|o| o.0 == OPT_CONTENT_FORMAT).map(|o| cf_name(&o.1)).unwrap_or_default();
    Ok(CoapResponse {
        code: code_str(r.code),
        success: r.code >> 5 == 2,
        content_format: cf,
        payload: render_payload(&r.payload),
        payload_hex: hex(&r.payload),
        size_bytes: r.payload.len(),
        duration_ms: start.elapsed().as_millis() as u64,
    })
}

#[derive(Serialize, Clone, Debug)]
pub struct CoapResource {
    pub path: String,
    pub attrs: Vec<(String, String)>,
}

pub(crate) fn parse_links(s: &str) -> Vec<CoapResource> {
    let (mut parts, mut cur, mut q) = (Vec::new(), String::new(), false);
    for ch in s.chars() {
        match ch {
            '"' => {
                q = !q;
                cur.push(ch)
            }
            ',' if !q => parts.push(std::mem::take(&mut cur)),
            _ => cur.push(ch),
        }
    }
    parts.push(cur);
    parts
        .iter()
        .filter_map(|p| {
            let p = p.trim();
            let end = p.find('>')?;
            let path = p.strip_prefix('<')?.get(..end - 1)?.to_string();
            let attrs = p[end + 1..]
                .split(';')
                .filter(|a| !a.trim().is_empty())
                .map(|a| match a.split_once('=') {
                    Some((k, v)) => (k.trim().to_string(), v.trim().trim_matches('"').to_string()),
                    None => (a.trim().to_string(), String::new()),
                })
                .collect();
            Some(CoapResource { path, attrs })
        })
        .collect()
}

/// GET /.well-known/core dengan dukungan Block2 (maks 16 blok).
async fn fetch_core(host: &str, port: u16, tmo: Duration) -> Result<String, String> {
    let sock = socket_to(host, port).await?;
    let mut all = Vec::new();
    let mut num = 0u32;
    for _ in 0..16 {
        let (mid, token) = new_ids();
        let mut options = path_options("/.well-known/core", "");
        if num > 0 {
            let v = (num << 4) | 0x06; // szx=6 (1024 byte)
            let bytes: Vec<u8> = v.to_be_bytes().iter().skip_while(|b| **b == 0).cloned().collect();
            options.push((OPT_BLOCK2, bytes));
        }
        let req = CoapMsg { mtype: 0, code: 1, mid, token, options, payload: vec![] };
        let r = exchange(&sock, &req, tmo).await?;
        if r.code >> 5 != 2 {
            return Err(format!("Server membalas {}", code_str(r.code)));
        }
        all.extend_from_slice(&r.payload);
        let more = r
            .options
            .iter()
            .find(|o| o.0 == OPT_BLOCK2)
            .map(|o| o.1.iter().fold(0u32, |a, b| a << 8 | *b as u32))
            .map(|v| (v & 0x08 != 0, v >> 4));
        match more {
            Some((true, n)) => num = n + 1,
            _ => break,
        }
    }
    Ok(String::from_utf8_lossy(&all).to_string())
}

#[tauri::command]
pub async fn coap_discover(host: String, port: u16, timeout_ms: u64) -> Result<Vec<CoapResource>, String> {
    let s = fetch_core(&host, port, Duration::from_millis(timeout_ms.clamp(300, 15_000))).await?;
    Ok(parse_links(&s))
}

#[derive(Serialize, Clone, Debug)]
pub struct CoapNode {
    pub address: String,
    pub resources: Vec<CoapResource>,
}

#[tauri::command]
pub async fn coap_multicast(timeout_ms: u64) -> Result<Vec<CoapNode>, String> {
    let sock = UdpSocket::bind("0.0.0.0:0").await.map_err(|e| e.to_string())?;
    let _ = sock.set_multicast_ttl_v4(1);
    let (mid, token) = new_ids();
    let req = CoapMsg {
        mtype: 1, // NON
        code: 1,
        mid,
        token: token.clone(),
        options: path_options("/.well-known/core", ""),
        payload: vec![],
    };
    let dest: SocketAddr = "224.0.1.187:5683".parse().unwrap();
    sock.send_to(&encode(&req), dest).await.map_err(|e| format!("Gagal kirim multicast: {e}"))?;
    let deadline = Instant::now() + Duration::from_millis(timeout_ms.clamp(500, 10_000));
    let mut buf = [0u8; 2048];
    let mut nodes: Vec<CoapNode> = Vec::new();
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        match timeout(left, sock.recv_from(&mut buf)).await {
            Ok(Ok((n, from))) => {
                if let Some(m) = decode(&buf[..n]) {
                    if m.token == token && m.code >> 5 == 2 {
                        let addr = from.to_string();
                        if !nodes.iter().any(|x| x.address == addr) {
                            nodes.push(CoapNode {
                                address: addr,
                                resources: parse_links(&String::from_utf8_lossy(&m.payload)),
                            });
                        }
                    }
                }
            }
            Ok(Err(e)) if crate::discovery::is_udp_reset(&e) => continue,
            _ => break,
        }
    }
    Ok(nodes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let m = CoapMsg {
            mtype: 0,
            code: 1,
            mid: 0x1234,
            token: vec![1, 2],
            options: path_options("/a/very-long-segment-name-over-twelve/x", "k=v"),
            payload: b"hi".to_vec(),
        };
        let d = decode(&encode(&m)).unwrap();
        assert_eq!(d.options, {
            let mut o = m.options.clone();
            o.sort_by_key(|x| x.0);
            o
        });
        assert_eq!(d.payload, b"hi");
        assert_eq!(code_str(0x45), "2.05 Content");
    }

    #[test]
    fn links() {
        let l = parse_links(r#"</s/t>;rt="temp,c";ct=0,</a>;obs"#);
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].path, "/s/t");
        assert_eq!(l[0].attrs[0], ("rt".into(), "temp,c".into()));
    }
}
