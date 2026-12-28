//! IoT Scanner - REST/HTTP API client dan probe endpoint umum perangkat IoT.

use reqwest::{redirect::Policy, Method};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;

const MAX_BODY: usize = 512 * 1024;

#[derive(Deserialize, Debug)]
pub struct RestParams {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub auth_kind: String, // "none" | "basic" | "bearer"
    pub auth_user: Option<String>,
    pub auth_secret: Option<String>,
    pub body: Option<String>,
    pub timeout_ms: u64,
    pub insecure_tls: bool,
    pub follow_redirects: bool,
}

#[derive(Serialize, Debug)]
pub struct RestResponse {
    pub status: u16,
    pub status_text: String,
    pub duration_ms: u64,
    pub size_bytes: usize,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub truncated: bool,
    pub final_url: String,
    pub content_type: String,
}

fn client(insecure: bool, follow: bool, timeout_ms: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("IoT-Scanner/0.1")
        .timeout(Duration::from_millis(timeout_ms.clamp(500, 60_000)))
        .danger_accept_invalid_certs(insecure)
        .redirect(if follow { Policy::limited(5) } else { Policy::none() })
        .build()
        .map_err(|e| e.to_string())
}

/// Baca body sampai habis tetapi simpan paling banyak `max` byte. Return (isi, total byte diterima).
/// Berhenti setelah 64 MB agar perangkat yang mengirim data tanpa akhir tidak menahan scan.
pub(crate) async fn read_capped(resp: &mut reqwest::Response, max: usize) -> (Vec<u8>, usize) {
    const MAX_DRAIN: usize = 64 * 1024 * 1024;
    let (mut buf, mut total) = (Vec::new(), 0usize);
    while let Ok(Some(chunk)) = resp.chunk().await {
        total += chunk.len();
        let take = chunk.len().min(max - buf.len());
        buf.extend_from_slice(&chunk[..take]);
        if total >= MAX_DRAIN {
            break;
        }
    }
    (buf, total)
}

fn check_url(url: &str) -> Result<(), String> {
    let u = url.trim().to_lowercase();
    if u.starts_with("http://") || u.starts_with("https://") {
        Ok(())
    } else {
        Err("URL harus diawali http:// atau https://".into())
    }
}

#[tauri::command]
pub async fn rest_request(params: RestParams) -> Result<RestResponse, String> {
    check_url(&params.url)?;
    let method = match params.method.to_uppercase().as_str() {
        m @ ("GET" | "POST" | "PUT" | "PATCH" | "DELETE" | "HEAD" | "OPTIONS") => {
            Method::from_bytes(m.as_bytes()).map_err(|e| e.to_string())?
        }
        other => return Err(format!("Method tidak didukung: {other}")),
    };
    let c = client(params.insecure_tls, params.follow_redirects, params.timeout_ms)?;
    let mut rb = c.request(method, params.url.trim());
    for (k, v) in &params.headers {
        if !k.trim().is_empty() {
            rb = rb.header(k.trim(), v.trim());
        }
    }
    match params.auth_kind.as_str() {
        "basic" => {
            rb = rb.basic_auth(
                params.auth_user.clone().unwrap_or_default(),
                params.auth_secret.clone(),
            )
        }
        "bearer" => rb = rb.bearer_auth(params.auth_secret.clone().unwrap_or_default()),
        _ => {}
    }
    if let Some(b) = params.body.as_ref().filter(|b| !b.is_empty()) {
        rb = rb.body(b.clone());
    }

    let start = Instant::now();
    let mut resp = rb.send().await.map_err(|e| {
        if e.is_timeout() {
            "Timeout: server tidak merespons.".to_string()
        } else if e.is_connect() {
            format!("Koneksi gagal: {e}")
        } else {
            e.to_string()
        }
    })?;
    let status = resp.status();
    let final_url = resp.url().to_string();
    let headers: Vec<(String, String)> = resp
        .headers()
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or("<binary>").to_string()))
        .collect();
    let content_type = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();

    let mut buf: Vec<u8> = Vec::new();
    let mut total = 0usize;
    let mut truncated = false;
    while let Some(chunk) = resp.chunk().await.map_err(|e| e.to_string())? {
        total += chunk.len();
        if buf.len() < MAX_BODY {
            let take = chunk.len().min(MAX_BODY - buf.len());
            buf.extend_from_slice(&chunk[..take]);
            if take < chunk.len() {
                truncated = true;
            }
        } else {
            truncated = true;
        }
    }
    let duration_ms = start.elapsed().as_millis() as u64;

    let mut body = String::from_utf8_lossy(&buf).to_string();
    if !truncated {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) {
            if let Ok(p) = serde_json::to_string_pretty(&v) {
                body = p;
            }
        }
    }
    Ok(RestResponse {
        status: status.as_u16(),
        status_text: status.canonical_reason().unwrap_or("").to_string(),
        duration_ms,
        size_bytes: total,
        headers,
        body,
        truncated,
        final_url,
        content_type,
    })
}

#[derive(Serialize, Clone, Debug)]
pub struct ProbeHit {
    pub path: String,
    pub status: u16,
    pub content_type: String,
    pub server: String,
    pub size_bytes: usize,
    pub note: String,
}

const PROBE_PATHS: &[&str] = &[
    "/", "/api", "/api/v1", "/api/v1/status", "/status", "/health", "/healthz", "/info",
    "/version", "/system", "/metrics", "/swagger.json", "/openapi.json", "/api-docs",
    "/.well-known/core", "/devices", "/api/devices", "/sensors", "/admin", "/login",
];

#[tauri::command]
pub async fn rest_probe(base_url: String, insecure_tls: bool) -> Result<Vec<ProbeHit>, String> {
    check_url(&base_url)?;
    let base = base_url.trim().trim_end_matches('/').to_string();
    let c = client(insecure_tls, false, 4000)?;
    let sem = Arc::new(Semaphore::new(6));
    let mut tasks = Vec::new();
    for path in PROBE_PATHS {
        let (c, sem, url, path) = (c.clone(), sem.clone(), format!("{base}{path}"), path.to_string());
        tasks.push(tokio::spawn(async move {
            let _p = sem.acquire().await.ok()?;
            let mut r = c.get(&url).send().await.ok()?;
            let st = r.status().as_u16();
            let ct = r.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
            let server = r.headers().get("server").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
            let (_, size) = read_capped(&mut r, 0).await;
            Some(ProbeHit { path, status: st, content_type: ct, server, size_bytes: size, note: String::new() })
        }));
    }
    let mut reached = false;
    let mut hits = Vec::new();
    for t in tasks {
        if let Ok(Some(mut h)) = t.await {
            reached = true;
            h.note = match h.status {
                200..=299 => "Tersedia",
                300..=399 => "Redirect",
                401 | 403 => "Ada, butuh autentikasi",
                405 => "Ada, method GET tidak diizinkan",
                _ => "",
            }
            .to_string();
            if !h.note.is_empty() {
                hits.push(h);
            }
        }
    }
    if !reached {
        return Err("Tidak ada respons dari server (host tidak dapat dijangkau).".into());
    }
    Ok(hits)
}
