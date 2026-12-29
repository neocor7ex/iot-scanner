//! IoT Scanner - MQTT client (3.1.1) + broker probe, berbasis rumqttc.

use rumqttc::{AsyncClient, ConnAck, Event, Incoming, MqttOptions, QoS, TlsConfiguration, Transport};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::Mutex;
use tokio::task::JoinHandle;

const MAX_BUFFER: usize = 5000;
/// Batas total payload di buffer, supaya pesan besar tidak menghabiskan RAM (penting di Raspberry Pi).
const MAX_BUFFER_BYTES: usize = 16 * 1024 * 1024;
/// Default rumqttc hanya 10 KB: satu pesan lebih besar akan memutus koneksi.
const MAX_PACKET: usize = 1024 * 1024;

#[derive(Default)]
pub struct MqttState {
    inner: Mutex<Option<MqttConn>>,
}

struct MqttConn {
    client: AsyncClient,
    task: JoinHandle<()>,
    shared: Arc<Shared>,
    label: String,
}

#[derive(Default)]
struct Shared {
    connected: AtomicBool,
    messages: StdMutex<Buffer>,
    last_error: StdMutex<Option<String>>,
    subs: StdMutex<Vec<(String, u8)>>,
}

#[derive(Serialize, Clone, Debug)]
pub struct MqttMessage {
    pub seq: u64,
    pub ts_ms: u64,
    pub topic: String,
    pub payload: String,
    pub is_text: bool,
    pub size: usize,
    pub qos: u8,
    pub retain: bool,
}

/// Antrean pesan terbaru. `seq` selalu naik, juga setelah `clear`.
#[derive(Default)]
struct Buffer {
    queue: VecDeque<MqttMessage>,
    bytes: usize,
    last_seq: u64,
}

impl Buffer {
    fn push(&mut self, mut m: MqttMessage) {
        self.last_seq += 1;
        m.seq = self.last_seq;
        self.bytes += m.payload.len();
        self.queue.push_back(m);
        while self.queue.len() > MAX_BUFFER || self.bytes > MAX_BUFFER_BYTES {
            let Some(old) = self.queue.pop_front() else { break };
            self.bytes -= old.payload.len();
        }
    }

    /// Paling banyak `limit` pesan tertua setelah `since`. Antrean terurut, jadi cukup pencarian biner.
    fn since(&self, since: u64, limit: usize) -> Vec<MqttMessage> {
        let start = self.queue.partition_point(|m| m.seq <= since);
        self.queue.range(start..).take(limit).cloned().collect()
    }

    fn clear(&mut self) {
        self.queue.clear();
        self.bytes = 0;
    }
}

#[derive(Deserialize, Debug)]
pub struct MqttConnectParams {
    pub host: String,
    pub port: u16,
    pub client_id: String,
    pub username: Option<String>,
    pub password: Option<String>,
    pub tls: bool,
    pub keep_alive_s: u64,
}

fn qos_of(q: u8) -> QoS {
    match q {
        1 => QoS::AtLeastOnce,
        2 => QoS::ExactlyOnce,
        _ => QoS::AtMostOnce,
    }
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

fn options(p: &MqttConnectParams, id: String) -> Result<MqttOptions, String> {
    if p.host.trim().is_empty() {
        return Err("Host broker kosong.".into());
    }
    let mut o = MqttOptions::new(id, p.host.trim(), p.port);
    o.set_keep_alive(Duration::from_secs(p.keep_alive_s.clamp(5, 300)));
    o.set_max_packet_size(MAX_PACKET, MAX_PACKET);
    if let Some(u) = p.username.as_ref().filter(|u| !u.trim().is_empty()) {
        o.set_credentials(u.trim(), p.password.clone().unwrap_or_default());
    }
    if p.tls {
        o.set_transport(Transport::tls_with_config(TlsConfiguration::Native));
    }
    Ok(o)
}

fn to_msg(p: &rumqttc::Publish) -> MqttMessage {
    let (payload, is_text) = match std::str::from_utf8(&p.payload) {
        Ok(s) => {
            let end = s.char_indices().nth(8192).map_or(s.len(), |(i, _)| i);
            (s[..end].to_string(), true)
        }
        Err(_) => {
            let head = &p.payload[..p.payload.len().min(512)];
            let mut hex = String::with_capacity(head.len() * 3);
            for (i, b) in head.iter().enumerate() {
                let _ = write!(hex, "{}{b:02X}", if i == 0 { "" } else { " " });
            }
            (hex, false)
        }
    };
    MqttMessage {
        seq: 0, // diisi oleh Buffer::push
        ts_ms: now_ms(),
        topic: p.topic.clone(),
        payload,
        is_text,
        size: p.payload.len(),
        qos: p.qos as u8,
        retain: p.retain,
    }
}

#[tauri::command]
pub async fn mqtt_connect(state: tauri::State<'_, MqttState>, params: MqttConnectParams) -> Result<String, String> {
    mqtt_disconnect(state.clone()).await?;
    let id = if params.client_id.trim().is_empty() {
        format!("iot-scanner-{:x}", now_ms() & 0xFFFFFF)
    } else {
        params.client_id.trim().to_string()
    };
    let opts = options(&params, id)?;
    let (client, mut eventloop) = AsyncClient::new(opts, 100);
    let shared = Arc::new(Shared::default());

    let (sh, cl) = (shared.clone(), client.clone());
    let task = tokio::spawn(async move {
        loop {
            match eventloop.poll().await {
                Ok(Event::Incoming(Incoming::ConnAck(ConnAck { .. }))) => {
                    sh.connected.store(true, Ordering::SeqCst);
                    *sh.last_error.lock().unwrap() = None;
                    // clean session: pulihkan subscription setelah reconnect
                    let subs = sh.subs.lock().unwrap().clone();
                    for (t, q) in subs {
                        let _ = cl.try_subscribe(t, qos_of(q));
                    }
                }
                Ok(Event::Incoming(Incoming::Publish(p))) => {
                    let m = to_msg(&p);
                    sh.messages.lock().unwrap().push(m);
                }
                Ok(_) => {}
                Err(e) => {
                    sh.connected.store(false, Ordering::SeqCst);
                    *sh.last_error.lock().unwrap() = Some(e.to_string());
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            }
        }
    });

    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        if shared.connected.load(Ordering::SeqCst) {
            break;
        }
        if let Some(e) = shared.last_error.lock().unwrap().clone() {
            task.abort();
            return Err(format!("Koneksi MQTT gagal: {e}"));
        }
        if Instant::now() > deadline {
            task.abort();
            return Err("Timeout menunggu CONNACK dari broker.".into());
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let label = format!("{}:{}", params.host.trim(), params.port);
    *state.inner.lock().await = Some(MqttConn { client, task, shared, label: label.clone() });
    Ok(format!("Terhubung ke broker {label}"))
}

#[tauri::command]
pub async fn mqtt_disconnect(state: tauri::State<'_, MqttState>) -> Result<(), String> {
    if let Some(c) = state.inner.lock().await.take() {
        let _ = c.client.disconnect().await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        c.task.abort();
    }
    Ok(())
}

async fn with_conn<T>(
    state: &tauri::State<'_, MqttState>,
    f: impl FnOnce(&MqttConn) -> T,
) -> Result<T, String> {
    state.inner.lock().await.as_ref().map(f).ok_or_else(|| "Belum terhubung ke broker MQTT.".to_string())
}

#[derive(Serialize)]
pub struct MqttPoll {
    pub connected: bool,
    pub label: String,
    pub error: Option<String>,
    pub messages: Vec<MqttMessage>,
    pub subscriptions: Vec<(String, u8)>,
}

#[tauri::command]
pub async fn mqtt_poll(
    state: tauri::State<'_, MqttState>,
    since: u64,
    limit: usize,
) -> Result<Option<MqttPoll>, String> {
    let g = state.inner.lock().await;
    let Some(c) = g.as_ref() else { return Ok(None) };
    let messages = c.shared.messages.lock().unwrap().since(since, limit);
    Ok(Some(MqttPoll {
        connected: c.shared.connected.load(Ordering::SeqCst),
        label: c.label.clone(),
        error: c.shared.last_error.lock().unwrap().clone(),
        messages,
        subscriptions: c.shared.subs.lock().unwrap().clone(),
    }))
}

#[tauri::command]
pub async fn mqtt_subscribe(state: tauri::State<'_, MqttState>, topic: String, qos: u8) -> Result<(), String> {
    let topic = topic.trim().to_string();
    if topic.is_empty() {
        return Err("Topic kosong.".into());
    }
    let (client, shared) = with_conn(&state, |c| (c.client.clone(), c.shared.clone())).await?;
    client.subscribe(topic.clone(), qos_of(qos)).await.map_err(|e| e.to_string())?;
    let mut subs = shared.subs.lock().unwrap();
    subs.retain(|s| s.0 != topic);
    subs.push((topic, qos));
    Ok(())
}

#[tauri::command]
pub async fn mqtt_unsubscribe(state: tauri::State<'_, MqttState>, topic: String) -> Result<(), String> {
    let (client, shared) = with_conn(&state, |c| (c.client.clone(), c.shared.clone())).await?;
    client.unsubscribe(topic.clone()).await.map_err(|e| e.to_string())?;
    shared.subs.lock().unwrap().retain(|s| s.0 != topic);
    Ok(())
}

#[tauri::command]
pub async fn mqtt_publish(
    state: tauri::State<'_, MqttState>,
    topic: String,
    payload: String,
    qos: u8,
    retain: bool,
) -> Result<(), String> {
    let topic = topic.trim().to_string();
    if topic.is_empty() || topic.contains('#') || topic.contains('+') {
        return Err("Topic publish tidak boleh kosong atau mengandung wildcard (+ / #).".into());
    }
    let client = with_conn(&state, |c| c.client.clone()).await?;
    client.publish(topic, qos_of(qos), retain, payload.into_bytes()).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn mqtt_clear(state: tauri::State<'_, MqttState>) -> Result<(), String> {
    with_conn(&state, |c| c.shared.messages.lock().unwrap().clear()).await
}

// ------------------------------------------------------------------ Probe

#[derive(Serialize, Debug)]
pub struct MqttTopic {
    pub topic: String,
    pub sample: String,
    pub retained: bool,
}

#[derive(Serialize, Debug)]
pub struct MqttProbeResult {
    pub accepted: bool,
    pub anonymous: bool,
    pub message: String,
    pub broker_version: Option<String>,
    pub topics: Vec<MqttTopic>,
}

/// Uji broker: apakah koneksi diterima (anonim bila tanpa kredensial) dan topic apa yang terlihat.
#[tauri::command]
pub async fn mqtt_probe(params: MqttConnectParams, listen_ms: u64) -> Result<MqttProbeResult, String> {
    let anonymous = params.username.as_ref().map(|u| u.trim().is_empty()).unwrap_or(true);
    let opts = options(&params, format!("iot-scanner-probe-{:x}", now_ms() & 0xFFFFFF))?;
    let (client, mut el) = AsyncClient::new(opts, 50);
    let listen = Duration::from_millis(listen_ms.clamp(1000, 15_000));
    let connect_deadline = Instant::now() + Duration::from_secs(8);
    let mut connected_at: Option<Instant> = None;
    let mut topics: Vec<MqttTopic> = Vec::new();
    let mut version = None;

    loop {
        let limit = match connected_at {
            Some(t) => t + listen,
            None => connect_deadline,
        };
        let left = limit.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        match tokio::time::timeout(left, el.poll()).await {
            Err(_) => break,
            Ok(Err(e)) => {
                return Ok(MqttProbeResult {
                    accepted: false,
                    anonymous,
                    message: format!("Koneksi ditolak / gagal: {e}"),
                    broker_version: None,
                    topics: vec![],
                });
            }
            Ok(Ok(Event::Incoming(Incoming::ConnAck(_)))) => {
                connected_at = Some(Instant::now());
                let _ = client.try_subscribe("#", QoS::AtMostOnce);
                let _ = client.try_subscribe("$SYS/#", QoS::AtMostOnce);
            }
            Ok(Ok(Event::Incoming(Incoming::Publish(p)))) => {
                let text = String::from_utf8_lossy(&p.payload).chars().take(200).collect::<String>();
                if p.topic == "$SYS/broker/version" {
                    version = Some(text.clone());
                }
                if topics.len() < 300 && !topics.iter().any(|t| t.topic == p.topic) {
                    topics.push(MqttTopic { topic: p.topic.clone(), sample: text, retained: p.retain });
                }
            }
            Ok(Ok(_)) => {}
        }
    }
    let _ = client.disconnect().await;
    if connected_at.is_none() {
        return Ok(MqttProbeResult {
            accepted: false,
            anonymous,
            message: "Timeout menunggu CONNACK.".into(),
            broker_version: None,
            topics: vec![],
        });
    }
    topics.sort_by(|a, b| a.topic.cmp(&b.topic));
    Ok(MqttProbeResult {
        accepted: true,
        anonymous,
        message: if anonymous {
            format!("Koneksi ANONIM diterima. {} topic terlihat saat subscribe '#'.", topics.len())
        } else {
            format!("Login diterima. {} topic terlihat.", topics.len())
        },
        broker_version: version,
        topics,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn msg(payload: String) -> MqttMessage {
        MqttMessage { seq: 0, ts_ms: 0, topic: "t".into(), size: payload.len(), payload, is_text: true, qos: 0, retain: false }
    }

    #[test]
    fn buffer_batch_dan_batas() {
        let mut b = Buffer::default();
        for _ in 0..MAX_BUFFER + 10 {
            b.push(msg("x".into()));
        }
        assert_eq!(b.queue.len(), MAX_BUFFER);
        assert_eq!(b.since(0, 3).iter().map(|m| m.seq).collect::<Vec<_>>(), vec![11, 12, 13]);
        assert_eq!(b.since(5008, 100).len(), 2);
        assert!(b.since(0, 0).is_empty() && b.since(9999, 10).is_empty());
        b.clear();
        assert_eq!(b.bytes, 0);
        b.push(msg("y".into()));
        assert_eq!(b.since(0, 10)[0].seq, MAX_BUFFER as u64 + 11);
        for _ in 0..20 {
            b.push(msg("z".repeat(1024 * 1024)));
        }
        assert!(b.bytes <= MAX_BUFFER_BYTES && b.queue.len() <= 16);
    }
}
