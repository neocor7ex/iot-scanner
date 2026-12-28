//! IoT Scanner - Modbus TCP client (read-only) + scanner.
//! Sengaja TIDAK menyediakan fungsi tulis (write) agar aman dipakai pada perangkat industri.

use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::Semaphore;
use tokio::time::timeout;

#[derive(Debug)]
enum MbErr {
    Io(String),
    Exception(u8),
}

impl MbErr {
    fn text(&self) -> String {
        match self {
            MbErr::Io(e) => e.clone(),
            MbErr::Exception(c) => format!("Modbus exception 0x{c:02X}: {}", exception_name(*c)),
        }
    }
}

fn exception_name(c: u8) -> &'static str {
    match c {
        1 => "Illegal Function",
        2 => "Illegal Data Address",
        3 => "Illegal Data Value",
        4 => "Server Device Failure",
        5 => "Acknowledge",
        6 => "Server Device Busy",
        8 => "Memory Parity Error",
        10 => "Gateway Path Unavailable",
        11 => "Gateway Target Device Failed to Respond",
        _ => "Unknown",
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect::<Vec<_>>().join(" ")
}

async fn connect(host: &str, port: u16, tmo: Duration) -> Result<TcpStream, String> {
    let addr = format!("{host}:{port}");
    match timeout(tmo, TcpStream::connect(&addr)).await {
        Ok(Ok(s)) => {
            let _ = s.set_nodelay(true);
            Ok(s)
        }
        Ok(Err(e)) => Err(format!("Koneksi ke {addr} gagal: {e}")),
        Err(_) => Err(format!("Timeout koneksi ke {addr}")),
    }
}

/// Kirim satu PDU, kembalikan (PDU respons, ADU request, ADU respons).
async fn transact(
    stream: &mut TcpStream,
    tid: u16,
    unit: u8,
    pdu: &[u8],
    tmo: Duration,
) -> Result<(Vec<u8>, Vec<u8>, Vec<u8>), MbErr> {
    let mut req = Vec::with_capacity(7 + pdu.len());
    req.extend_from_slice(&tid.to_be_bytes());
    req.extend_from_slice(&[0, 0]);
    req.extend_from_slice(&((pdu.len() as u16 + 1).to_be_bytes()));
    req.push(unit);
    req.extend_from_slice(pdu);
    stream.write_all(&req).await.map_err(|e| MbErr::Io(e.to_string()))?;

    let deadline = Instant::now() + tmo;
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(MbErr::Io("Timeout menunggu respons".into()));
        }
        let mut head = [0u8; 7];
        match timeout(left, stream.read_exact(&mut head)).await {
            Err(_) => return Err(MbErr::Io("Timeout menunggu respons".into())),
            Ok(Err(e)) => return Err(MbErr::Io(format!("Koneksi terputus: {e}"))),
            Ok(Ok(_)) => {}
        }
        let rtid = u16::from_be_bytes([head[0], head[1]]);
        let len = u16::from_be_bytes([head[4], head[5]]) as usize;
        if head[2] != 0 || head[3] != 0 || !(2..=254).contains(&len) {
            return Err(MbErr::Io("Respons bukan frame Modbus TCP yang valid".into()));
        }
        let mut body = vec![0u8; len - 1];
        match timeout(left, stream.read_exact(&mut body)).await {
            Err(_) => return Err(MbErr::Io("Timeout membaca body respons".into())),
            Ok(Err(e)) => return Err(MbErr::Io(format!("Koneksi terputus: {e}"))),
            Ok(Ok(_)) => {}
        }
        if rtid != tid {
            continue; // respons terlambat dari request sebelumnya
        }
        let mut adu = head.to_vec();
        adu.extend_from_slice(&body);
        if body[0] & 0x80 != 0 {
            return Err(MbErr::Exception(*body.get(1).unwrap_or(&0)));
        }
        return Ok((body, req, adu));
    }
}

#[derive(Deserialize, Debug)]
pub struct ModbusReadParams {
    pub host: String,
    pub port: u16,
    pub unit_id: u8,
    pub function: u8, // 1 coils, 2 discrete inputs, 3 holding, 4 input
    pub address: u16,
    pub count: u16,
    pub timeout_ms: u64,
}

#[derive(Serialize, Debug)]
pub struct ModbusReadResult {
    pub function: u8,
    pub address: u16,
    pub count: u16,
    pub registers: Vec<u16>,
    pub bits: Vec<bool>,
    pub duration_ms: u64,
    pub request_hex: String,
    pub response_hex: String,
}

async fn read_inner(p: &ModbusReadParams) -> Result<ModbusReadResult, String> {
    let is_bits = matches!(p.function, 1 | 2);
    if !matches!(p.function, 1..=4) {
        return Err("Function code harus 1, 2, 3, atau 4 (read-only).".into());
    }
    let max = if is_bits { 2000 } else { 125 };
    if p.count == 0 || p.count > max {
        return Err(format!("Jumlah harus 1..{max} untuk function {}.", p.function));
    }
    if p.address as u32 + p.count as u32 > 65536 {
        return Err("Address + jumlah melewati 65535.".into());
    }
    let tmo = Duration::from_millis(p.timeout_ms.clamp(200, 10_000));
    let mut stream = connect(&p.host, p.port, tmo).await?;
    let pdu = [
        p.function,
        (p.address >> 8) as u8,
        p.address as u8,
        (p.count >> 8) as u8,
        p.count as u8,
    ];
    let start = Instant::now();
    let (resp, req, adu) = transact(&mut stream, 1, p.unit_id, &pdu, tmo)
        .await
        .map_err(|e| e.text())?;
    let dur = start.elapsed().as_millis() as u64;

    let bc = *resp.get(1).ok_or("Respons terlalu pendek")? as usize;
    let data = resp.get(2..2 + bc).ok_or("Panjang data respons tidak sesuai")?;
    let (mut registers, mut bits) = (Vec::new(), Vec::new());
    if is_bits {
        for i in 0..p.count as usize {
            let byte = data.get(i / 8).ok_or("Data bit kurang")?;
            bits.push(byte >> (i % 8) & 1 == 1);
        }
    } else {
        if data.len() < p.count as usize * 2 {
            return Err("Data register kurang".into());
        }
        for c in data.chunks_exact(2).take(p.count as usize) {
            registers.push(u16::from_be_bytes([c[0], c[1]]));
        }
    }
    Ok(ModbusReadResult {
        function: p.function,
        address: p.address,
        count: p.count,
        registers,
        bits,
        duration_ms: dur,
        request_hex: hex(&req),
        response_hex: hex(&adu),
    })
}

#[tauri::command]
pub async fn modbus_read(params: ModbusReadParams) -> Result<ModbusReadResult, String> {
    read_inner(&params).await
}

async fn device_id(stream: &mut TcpStream, unit: u8, tmo: Duration) -> Vec<(String, String)> {
    // FC 43 / MEI 0x0E: Read Device Identification (basic)
    let pdu = [0x2B, 0x0E, 0x01, 0x00];
    let Ok((resp, _, _)) = transact(stream, 0x0F0F, unit, &pdu, tmo).await else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if resp.len() < 7 {
        return out;
    }
    let n = resp[6] as usize;
    let mut i = 7;
    for _ in 0..n {
        if i + 2 > resp.len() {
            break;
        }
        let (id, l) = (resp[i], resp[i + 1] as usize);
        i += 2;
        let Some(v) = resp.get(i..i + l) else { break };
        i += l;
        let name = match id {
            0 => "VendorName",
            1 => "ProductCode",
            2 => "Revision",
            3 => "VendorUrl",
            4 => "ProductName",
            5 => "ModelName",
            6 => "ApplicationName",
            _ => "Object",
        };
        out.push((name.to_string(), String::from_utf8_lossy(v).to_string()));
    }
    out
}

#[derive(Serialize, Clone, Debug)]
pub struct ModbusUnit {
    pub unit_id: u8,
    pub status: String,
    pub device_id: Vec<(String, String)>,
}

#[derive(Serialize, Clone, Debug)]
pub struct ModbusScanHit {
    pub host: String,
    pub port: u16,
    pub units: Vec<ModbusUnit>,
}

/// Probe satu host:port. Mengembalikan None jika port tertutup.
pub(crate) async fn probe_modbus(
    host: &str,
    port: u16,
    unit_start: u8,
    unit_end: u8,
    tmo: Duration,
) -> Option<ModbusScanHit> {
    let mut stream = connect(host, port, tmo).await.ok()?;
    let mut units = Vec::new();
    for (n, unit) in (unit_start..=unit_end).enumerate() {
        let pdu = [3u8, 0, 0, 0, 1];
        match transact(&mut stream, 100 + n as u16, unit, &pdu, tmo).await {
            Ok(_) => units.push((unit, "OK (holding register 0 terbaca)".to_string())),
            Err(MbErr::Exception(c)) => {
                units.push((unit, format!("Merespons: {}", exception_name(c))))
            }
            Err(MbErr::Io(e)) if e.contains("terputus") || e.contains("valid") => break,
            Err(_) => {}
        }
    }
    let mut out = Vec::new();
    for (unit, status) in units {
        let id = device_id(&mut stream, unit, tmo).await;
        out.push(ModbusUnit { unit_id: unit, status, device_id: id });
    }
    Some(ModbusScanHit { host: host.to_string(), port, units: out })
}

#[tauri::command]
pub async fn modbus_scan(
    target: String,
    ports: Vec<u16>,
    unit_start: u8,
    unit_end: u8,
    timeout_ms: u64,
) -> Result<Vec<ModbusScanHit>, String> {
    let hosts = crate::opc::expand_hosts(&target)?;
    let ports = if ports.is_empty() { vec![502] } else { ports };
    let (a, b) = (unit_start.min(unit_end), unit_start.max(unit_end));
    if b - a > 31 {
        return Err("Rentang Unit ID dibatasi maksimal 32 unit per scan.".into());
    }
    let tmo = Duration::from_millis(timeout_ms.clamp(200, 3000));
    let sem = Arc::new(Semaphore::new(48));
    let mut tasks = Vec::new();
    for host in hosts {
        for &port in &ports {
            let (sem, host) = (sem.clone(), host.clone());
            tasks.push(tokio::spawn(async move {
                let _p = sem.acquire().await.ok()?;
                probe_modbus(&host, port, a, b, tmo).await
            }));
        }
    }
    let mut hits = Vec::new();
    for t in tasks {
        if let Ok(Some(h)) = t.await {
            hits.push(h);
        }
    }
    hits.sort_by_cached_key(|h| (crate::discovery::host_key(&h.host), h.port));
    Ok(hits)
}
