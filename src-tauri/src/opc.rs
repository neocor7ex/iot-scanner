//! IoT Scanner - OPC UA client engine (mirip UaExpert):
//! discovery endpoint, connect (security + auth), browse address space,
//! read atribut node, dan network scanner (port 4840).

use opcua::client::{ClientBuilder, DataChangeCallback, IdentityToken, Session};
use opcua::types::{
    AttributeId, BrowseDescription, BrowseDirection, DataValue, EndpointDescription,
    MessageSecurityMode, MonitoredItemCreateRequest, MonitoringMode, MonitoringParameters,
    NodeClass, NodeId, ObjectId, ReadValueId, ReferenceTypeId, TimestampsToReturn,
    UserTokenPolicy, UserTokenType, Variant, WriteValue,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;
use tokio::sync::{Mutex, Semaphore};
use tokio::task::JoinHandle;

#[derive(Default)]
pub struct OpcState {
    inner: Mutex<Option<Connection>>,
}

struct Connection {
    session: Arc<Session>,
    handle: JoinHandle<opcua::types::StatusCode>,
    endpoint_url: String,
    monitor: Monitor,
}

/// Subscription OPC UA: server mengirim notifikasi perubahan nilai (bukan polling Read).
#[derive(Default)]
struct Monitor {
    subscription_id: Option<u32>,
    /// node_id -> monitored item id
    items: HashMap<String, u32>,
    /// node_id -> nama tipe data (dibaca sekali saat item ditambahkan)
    types: Arc<StdMutex<HashMap<String, String>>>,
    /// nilai terakhir dari notifikasi
    values: Arc<StdMutex<HashMap<String, OpcValue>>>,
}

#[derive(Serialize, Clone, Debug)]
pub struct OpcEndpoint {
    pub url: String,
    pub security_policy: String, // "None", "Basic256Sha256", ...
    pub security_mode: String,   // "None", "Sign", "SignAndEncrypt"
    pub security_level: u8,
    pub user_tokens: Vec<String>, // "Anonymous", "UserName", "Certificate", "IssuedToken"
}

#[derive(Serialize, Clone, Debug)]
pub struct OpcNodeRef {
    pub node_id: String,
    pub browse_name: String,
    pub display_name: String,
    pub node_class: String,
    pub type_definition: String,
    pub has_children: bool,
}

#[derive(Serialize, Clone, Debug)]
pub struct OpcAttribute {
    pub name: String,
    pub value: String,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct OpcValue {
    pub node_id: String,
    pub value: String,
    pub data_type: String,
    pub status: String,
    pub source_timestamp: String,
    pub server_timestamp: String,
}

#[derive(Deserialize, Debug)]
pub struct ConnectParams {
    pub url: String,
    pub security_policy: String,
    pub security_mode: String,
    pub username: Option<String>,
    pub password: Option<String>,
    /// Percayai (dan simpan) sertifikat server yang belum dikenal. Default: false.
    #[serde(default)]
    pub trust_server_cert: bool,
}

fn parse_mode(mode: &str) -> MessageSecurityMode {
    match mode {
        "Sign" => MessageSecurityMode::Sign,
        "SignAndEncrypt" => MessageSecurityMode::SignAndEncrypt,
        _ => MessageSecurityMode::None,
    }
}

fn mode_str(m: MessageSecurityMode) -> &'static str {
    match m {
        MessageSecurityMode::Sign => "Sign",
        MessageSecurityMode::SignAndEncrypt => "SignAndEncrypt",
        _ => "None",
    }
}

fn policy_name(uri: &str) -> String {
    uri.rsplit('#').next().unwrap_or(uri).to_string()
}

/// Folder data aplikasi milik user (bukan folder temp bersama):
/// Windows: %LOCALAPPDATA%\iot-scanner, Linux: $XDG_DATA_HOME/iot-scanner atau ~/.local/share/iot-scanner.
pub(crate) fn app_data_dir() -> Result<PathBuf, String> {
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share")))
    }
    .ok_or("Folder data user tidak ditemukan (LOCALAPPDATA / HOME tidak diset).")?;
    let dir = base.join("iot-scanner");
    ensure_private_dir(&dir)?;
    Ok(dir)
}

/// Buat folder dan (di Linux) batasi aksesnya hanya untuk pemilik (0700),
/// karena berisi kunci privat klien OPC UA.
fn ensure_private_dir(p: &Path) -> Result<(), String> {
    std::fs::create_dir_all(p).map_err(|e| format!("Gagal membuat folder {}: {e}", p.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("Gagal mengatur izin folder {}: {e}", p.display()))?;
    }
    Ok(())
}

/// PKI untuk sesi (Connect). Hanya sertifikat yang ada di `trusted/` yang diterima.
fn session_pki_dir() -> Result<PathBuf, String> {
    let p = app_data_dir()?.join("pki");
    ensure_private_dir(&p)?;
    Ok(p)
}

/// PKI terpisah untuk discovery/scan (GetEndpoints lewat kanal None), supaya
/// sertifikat yang tersimpan otomatis saat discovery TIDAK ikut dipercaya untuk sesi.
fn discovery_pki_dir() -> Result<PathBuf, String> {
    let p = app_data_dir()?.join("pki-discovery");
    ensure_private_dir(&p)?;
    Ok(p)
}

fn build_client(trust: bool, pki: PathBuf) -> Result<opcua::client::Client, String> {
    ClientBuilder::new()
        .application_name("IoT Scanner")
        .application_uri("urn:iot-scanner:client")
        .product_uri("urn:iot-scanner")
        .create_sample_keypair(true)
        .trust_server_certs(trust)
        .pki_dir(pki)
        .session_retry_limit(2)
        .client()
        .map_err(|e| e.join("; "))
}

fn endpoint_to_info(e: &EndpointDescription) -> OpcEndpoint {
    let tokens = e
        .user_identity_tokens
        .as_ref()
        .map(|v| {
            v.iter()
                .map(|t| match t.token_type {
                    UserTokenType::Anonymous => "Anonymous",
                    UserTokenType::UserName => "UserName",
                    UserTokenType::Certificate => "Certificate",
                    _ => "IssuedToken",
                })
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();
    OpcEndpoint {
        url: e.endpoint_url.as_ref().to_string(),
        security_policy: policy_name(e.security_policy_uri.as_ref()),
        security_mode: mode_str(e.security_mode).to_string(),
        security_level: e.security_level,
        user_tokens: tokens,
    }
}

pub(crate) async fn discover(url: &str) -> Result<Vec<EndpointDescription>, String> {
    let client = build_client(true, discovery_pki_dir()?)?;
    client
        .get_endpoints(url, &[], &[])
        .await
        .map_err(|e| format!("GetEndpoints gagal: {e}"))
}

#[tauri::command]
pub async fn opc_get_endpoints(url: String) -> Result<Vec<OpcEndpoint>, String> {
    let eps = tokio::time::timeout(Duration::from_secs(10), discover(url.trim()))
        .await
        .map_err(|_| "Timeout: server tidak merespons dalam 10 detik.".to_string())??;
    Ok(eps.iter().map(endpoint_to_info).collect())
}

async fn connect_session(
    params: &ConnectParams,
) -> Result<(Arc<Session>, JoinHandle<opcua::types::StatusCode>), String> {
    let identity = match (&params.username, &params.password) {
        (Some(u), Some(p)) if !u.trim().is_empty() => {
            IdentityToken::new_user_name(u.trim(), p.as_str())
        }
        _ => IdentityToken::Anonymous,
    };
    let token_policy = match identity {
        IdentityToken::Anonymous => UserTokenPolicy::anonymous(),
        _ => UserTokenPolicy {
            token_type: UserTokenType::UserName,
            ..UserTokenPolicy::anonymous()
        },
    };

    let endpoint: EndpointDescription = (
        params.url.trim(),
        params.security_policy.as_str(),
        parse_mode(&params.security_mode),
        token_policy,
    )
        .into();

    let pki = session_pki_dir()?;
    // Policy None tidak memakai kriptografi, jadi tidak ada sertifikat yang perlu dipercaya.
    let insecure_channel = params.security_policy.trim().eq_ignore_ascii_case("None");
    let trust = params.trust_server_cert || insecure_channel;
    if params.trust_server_cert {
        // Sertifikat yang pernah ditolak tetap diblokir selama ada di rejected/ (BadSecurityChecksFailed),
        // jadi kosongkan agar sertifikat server ini bisa disimpan ke trusted/.
        clear_rejected(&pki);
    }

    let mut client = build_client(trust, pki.clone())?;
    let (session, event_loop) = tokio::time::timeout(
        Duration::from_secs(10),
        client.connect_to_matching_endpoint(endpoint, identity),
    )
    .await
    .map_err(|_| "Timeout saat membuat sesi.".to_string())?
    .map_err(|e| cert_hint(format!("Koneksi gagal: {e}"), &pki))?;

    let handle = event_loop.spawn();
    let connected = tokio::time::timeout(Duration::from_secs(10), session.wait_for_connection())
        .await
        .unwrap_or(false);
    if !connected {
        handle.abort();
        let mut msg = "Gagal terhubung ke server (autentikasi/sertifikat ditolak?).".to_string();
        if !trust && has_rejected(&pki) {
            msg = cert_hint(format!("{msg} BadCertificateUntrusted"), &pki);
        }
        return Err(msg);
    }
    Ok((session, handle))
}

fn rejected_files(pki: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(pki.join("rejected"))
        .map(|rd| {
            rd.filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("der")))
                .collect()
        })
        .unwrap_or_default()
}

fn has_rejected(pki: &Path) -> bool {
    !rejected_files(pki).is_empty()
}

fn clear_rejected(pki: &Path) {
    for f in rejected_files(pki) {
        let _ = std::fs::remove_file(f);
    }
}

/// Tambahkan petunjuk bila koneksi gagal karena sertifikat server belum dipercaya.
fn cert_hint(msg: String, pki: &Path) -> String {
    let lower = msg.to_lowercase();
    if lower.contains("untrusted") || lower.contains("securitychecksfailed") || lower.contains("rejected") {
        format!(
            "{msg}\n\nSertifikat server belum dipercaya. Pastikan server ini memang milik Anda, lalu \
             centang \"Percayai sertifikat server ini\" dan Connect lagi, atau pindahkan file .der dari \
             {} ke {}.",
            pki.join("rejected").display(),
            pki.join("trusted").display()
        )
    } else {
        msg
    }
}

#[tauri::command]
pub async fn opc_connect(
    state: tauri::State<'_, OpcState>,
    params: ConnectParams,
) -> Result<String, String> {
    opc_disconnect(state.clone()).await?;
    let (session, handle) = connect_session(&params).await?;
    *state.inner.lock().await = Some(Connection {
        session,
        handle,
        endpoint_url: params.url.trim().to_string(),
        monitor: Monitor::default(),
    });
    Ok(format!("Terhubung ke {}", params.url.trim()))
}

#[tauri::command]
pub async fn opc_disconnect(state: tauri::State<'_, OpcState>) -> Result<(), String> {
    if let Some(conn) = state.inner.lock().await.take() {
        let _ = conn.session.disconnect().await;
        conn.handle.abort();
    }
    Ok(())
}

#[tauri::command]
pub async fn opc_status(state: tauri::State<'_, OpcState>) -> Result<Option<String>, String> {
    Ok(state.inner.lock().await.as_ref().map(|c| c.endpoint_url.clone()))
}

async fn session_of(state: &tauri::State<'_, OpcState>) -> Result<Arc<Session>, String> {
    state
        .inner
        .lock()
        .await
        .as_ref()
        .map(|c| c.session.clone())
        .ok_or_else(|| "Belum terhubung ke OPC UA server.".to_string())
}

fn parse_node(id: &str) -> Result<NodeId, String> {
    NodeId::from_str(id.trim()).map_err(|_| format!("NodeId tidak valid: {id}"))
}

#[tauri::command]
pub async fn opc_browse(
    state: tauri::State<'_, OpcState>,
    node_id: Option<String>,
) -> Result<Vec<OpcNodeRef>, String> {
    let session = session_of(&state).await?;
    browse_session(&session, node_id).await
}

async fn browse_session(
    session: &Session,
    node_id: Option<String>,
) -> Result<Vec<OpcNodeRef>, String> {
    let start = match node_id.as_deref() {
        Some(s) if !s.is_empty() => parse_node(s)?,
        _ => ObjectId::ObjectsFolder.into(),
    };

    let desc = BrowseDescription {
        node_id: start,
        browse_direction: BrowseDirection::Forward,
        reference_type_id: ReferenceTypeId::HierarchicalReferences.into(),
        include_subtypes: true,
        node_class_mask: 0,
        result_mask: 0x3F,
    };

    let results = session
        .browse(&[desc], 0, None)
        .await
        .map_err(|e| format!("Browse gagal: {e}"))?;

    let mut out = Vec::new();
    for r in results {
        if r.status_code.is_bad() {
            return Err(format!("Browse ditolak server: {}", r.status_code));
        }
        for rf in r.references.unwrap_or_default() {
            let class = rf.node_class;
            out.push(OpcNodeRef {
                node_id: rf.node_id.node_id.to_string(),
                browse_name: rf.browse_name.to_string(),
                display_name: rf.display_name.text.as_ref().to_string(),
                node_class: format!("{:?}", class),
                type_definition: rf.type_definition.node_id.to_string(),
                has_children: matches!(class, NodeClass::Object | NodeClass::View),
            });
        }
    }
    Ok(out)
}

fn type_name(id: &str) -> String {
    match id {
        "i=1" => "Boolean", "i=2" => "SByte", "i=3" => "Byte", "i=4" => "Int16",
        "i=5" => "UInt16", "i=6" => "Int32", "i=7" => "UInt32", "i=8" => "Int64",
        "i=9" => "UInt64", "i=10" => "Float", "i=11" => "Double", "i=12" => "String",
        "i=13" => "DateTime", "i=15" => "ByteString",
        other => other,
    }
    .to_string()
}

fn fmt_ts(t: &Option<opcua::types::DateTime>) -> String {
    t.as_ref().map(|d| d.to_string()).unwrap_or_default()
}

#[tauri::command]
pub async fn opc_read_values(
    state: tauri::State<'_, OpcState>,
    node_ids: Vec<String>,
) -> Result<Vec<OpcValue>, String> {
    let session = session_of(&state).await?;
    read_values_session(&session, node_ids).await
}

async fn read_values_session(
    session: &Session,
    node_ids: Vec<String>,
) -> Result<Vec<OpcValue>, String> {
    let mut reads = Vec::new();
    for id in &node_ids {
        let n = parse_node(id)?;
        reads.push(ReadValueId {
            node_id: n.clone(),
            attribute_id: AttributeId::Value as u32,
            ..Default::default()
        });
        reads.push(ReadValueId {
            node_id: n,
            attribute_id: AttributeId::DataType as u32,
            ..Default::default()
        });
    }
    let res = session
        .read(&reads, TimestampsToReturn::Both, 0.0)
        .await
        .map_err(|e| format!("Read gagal: {e}"))?;

    let mut out = Vec::new();
    for (i, id) in node_ids.iter().enumerate() {
        let v = res.get(i * 2).ok_or("Server mengirim hasil Read yang tidak lengkap.")?;
        let dt = res.get(i * 2 + 1);
        out.push(OpcValue {
            node_id: id.clone(),
            value: v
                .value
                .as_ref()
                .map(|x| x.to_string())
                .unwrap_or_else(|| "<null>".into()),
            data_type: dt
                .and_then(|d| d.value.as_ref())
                .map(|x| type_name(&x.to_string()))
                .unwrap_or_default(),
            status: v
                .status
                .map(|s| s.to_string())
                .unwrap_or_else(|| "Good".into()),
            source_timestamp: fmt_ts(&v.source_timestamp),
            server_timestamp: fmt_ts(&v.server_timestamp),
        });
    }
    Ok(out)
}

#[tauri::command]
pub async fn opc_read_attributes(
    state: tauri::State<'_, OpcState>,
    node_id: String,
) -> Result<Vec<OpcAttribute>, String> {
    let session = session_of(&state).await?;
    let n = parse_node(&node_id)?;
    let attrs = [
        ("NodeId", AttributeId::NodeId),
        ("NodeClass", AttributeId::NodeClass),
        ("BrowseName", AttributeId::BrowseName),
        ("DisplayName", AttributeId::DisplayName),
        ("Description", AttributeId::Description),
        ("Value", AttributeId::Value),
        ("DataType", AttributeId::DataType),
        ("ValueRank", AttributeId::ValueRank),
        ("AccessLevel", AttributeId::AccessLevel),
        ("UserAccessLevel", AttributeId::UserAccessLevel),
        ("MinimumSamplingInterval", AttributeId::MinimumSamplingInterval),
        ("Historizing", AttributeId::Historizing),
    ];
    let reads: Vec<ReadValueId> = attrs
        .iter()
        .map(|(_, a)| ReadValueId {
            node_id: n.clone(),
            attribute_id: *a as u32,
            ..Default::default()
        })
        .collect();
    let res = session
        .read(&reads, TimestampsToReturn::Neither, 0.0)
        .await
        .map_err(|e| format!("Read gagal: {e}"))?;

    Ok(attrs
        .iter()
        .zip(res.iter())
        .filter(|(_, r)| r.value.is_some())
        .map(|((name, _), r)| OpcAttribute {
            name: name.to_string(),
            value: r.value.as_ref().map(|v| v.to_string()).unwrap_or_default(),
        })
        .collect())
}

// ----------------------------------------------------------------------------
// Subscription (monitored items) & Write
// ----------------------------------------------------------------------------

fn data_value_to_opc(node_id: &str, dv: &DataValue, data_type: &str) -> OpcValue {
    OpcValue {
        node_id: node_id.to_string(),
        value: dv.value.as_ref().map(|x| x.to_string()).unwrap_or_else(|| "<null>".into()),
        data_type: data_type.to_string(),
        status: dv.status.map(|s| s.to_string()).unwrap_or_else(|| "Good".into()),
        source_timestamp: fmt_ts(&dv.source_timestamp),
        server_timestamp: fmt_ts(&dv.server_timestamp),
    }
}

async fn read_type_names(session: &Session, ids: &[NodeId]) -> Vec<String> {
    let reads: Vec<ReadValueId> = ids
        .iter()
        .map(|n| ReadValueId { node_id: n.clone(), attribute_id: AttributeId::DataType as u32, ..Default::default() })
        .collect();
    match session.read(&reads, TimestampsToReturn::Neither, 0.0).await {
        Ok(r) => r
            .iter()
            .map(|d| d.value.as_ref().map(|v| type_name(&v.to_string())).unwrap_or_default())
            .collect(),
        Err(_) => vec![String::new(); ids.len()],
    }
}

#[derive(Serialize, Debug)]
pub struct MonitorAddResult {
    pub node_id: String,
    pub ok: bool,
    pub message: String,
    pub revised_sampling_ms: f64,
}

async fn monitor_add_inner(
    session: &Session,
    mon: &mut Monitor,
    node_ids: Vec<String>,
    sampling_ms: f64,
) -> Result<Vec<MonitorAddResult>, String> {
    let mut ids = Vec::new();
    let mut out = Vec::new();
    for raw in node_ids {
        let id = raw.trim().to_string();
        if id.is_empty() || mon.items.contains_key(&id) {
            continue;
        }
        match parse_node(&id) {
            Ok(n) => ids.push((id, n)),
            Err(e) => out.push(MonitorAddResult { node_id: id, ok: false, message: e, revised_sampling_ms: 0.0 }),
        }
    }
    if ids.is_empty() {
        return Ok(out);
    }

    if mon.subscription_id.is_none() {
        let (values, types) = (mon.values.clone(), mon.types.clone());
        let cb = DataChangeCallback::new(move |dv, item| {
            let id = item.item_to_monitor().node_id.to_string();
            let t = types.lock().unwrap().get(&id).cloned().unwrap_or_default();
            values.lock().unwrap().insert(id.clone(), data_value_to_opc(&id, &dv, &t));
        });
        let sid = session
            .create_subscription(Duration::from_millis(250), 120, 20, 0, 0, true, cb)
            .await
            .map_err(|e| format!("CreateSubscription gagal: {e}"))?;
        mon.subscription_id = Some(sid);
    }
    let sid = mon.subscription_id.unwrap();

    let nodes: Vec<NodeId> = ids.iter().map(|(_, n)| n.clone()).collect();
    let names = read_type_names(session, &nodes).await;
    {
        let mut t = mon.types.lock().unwrap();
        for ((id, _), name) in ids.iter().zip(names.iter()) {
            t.insert(id.clone(), name.clone());
        }
    }

    let reqs: Vec<MonitoredItemCreateRequest> = ids
        .iter()
        .map(|(_, n)| {
            MonitoredItemCreateRequest::new(
                ReadValueId { node_id: n.clone(), attribute_id: AttributeId::Value as u32, ..Default::default() },
                MonitoringMode::Reporting,
                MonitoringParameters {
                    sampling_interval: sampling_ms.clamp(0.0, 60_000.0),
                    queue_size: 1,
                    discard_oldest: true,
                    ..Default::default()
                },
            )
        })
        .collect();
    let created = session
        .create_monitored_items(sid, TimestampsToReturn::Both, reqs)
        .await
        .map_err(|e| format!("CreateMonitoredItems gagal: {e}"))?;

    for ((id, _), c) in ids.into_iter().zip(created.iter()) {
        let st = c.result.status_code;
        if st.is_good() {
            mon.items.insert(id.clone(), c.result.monitored_item_id);
            out.push(MonitorAddResult {
                node_id: id,
                ok: true,
                message: "Monitored".into(),
                revised_sampling_ms: c.result.revised_sampling_interval,
            });
        } else {
            out.push(MonitorAddResult { node_id: id, ok: false, message: st.to_string(), revised_sampling_ms: 0.0 });
        }
    }
    Ok(out)
}

async fn monitor_remove_inner(session: &Session, mon: &mut Monitor, node_id: &str) -> Result<(), String> {
    let (Some(sid), Some(mid)) = (mon.subscription_id, mon.items.remove(node_id)) else {
        return Ok(());
    };
    session
        .delete_monitored_items(sid, &[mid])
        .await
        .map_err(|e| format!("DeleteMonitoredItems gagal: {e}"))?;
    mon.values.lock().unwrap().remove(node_id);
    Ok(())
}

#[tauri::command]
pub async fn opc_monitor_add(
    state: tauri::State<'_, OpcState>,
    node_ids: Vec<String>,
    sampling_ms: f64,
) -> Result<Vec<MonitorAddResult>, String> {
    let mut g = state.inner.lock().await;
    let conn = g.as_mut().ok_or("Belum terhubung ke OPC UA server.")?;
    let session = conn.session.clone();
    monitor_add_inner(&session, &mut conn.monitor, node_ids, sampling_ms).await
}

#[tauri::command]
pub async fn opc_monitor_remove(state: tauri::State<'_, OpcState>, node_id: String) -> Result<(), String> {
    let mut g = state.inner.lock().await;
    let conn = g.as_mut().ok_or("Belum terhubung ke OPC UA server.")?;
    let session = conn.session.clone();
    monitor_remove_inner(&session, &mut conn.monitor, &node_id).await
}

/// Ambil nilai terakhir dari cache notifikasi (tidak mengirim request ke server).
#[tauri::command]
pub async fn opc_monitor_values(state: tauri::State<'_, OpcState>) -> Result<Vec<OpcValue>, String> {
    let g = state.inner.lock().await;
    let Some(conn) = g.as_ref() else { return Ok(vec![]) };
    let vals = conn.monitor.values.lock().unwrap();
    Ok(conn
        .monitor
        .items
        .keys()
        .map(|id| vals.get(id).cloned().unwrap_or_else(|| OpcValue { node_id: id.clone(), ..Default::default() }))
        .collect())
}

/// Konversi teks dari UI ke Variant sesuai DataType node. Tipe lain ditolak.
fn parse_variant(type_name: &str, s: &str) -> Result<Variant, String> {
    let t = s.trim();
    let bad = |_| format!("Nilai '{t}' tidak valid untuk tipe {type_name}");
    Ok(match type_name {
        "Boolean" => match t.to_lowercase().as_str() {
            "true" | "1" | "on" => Variant::Boolean(true),
            "false" | "0" | "off" => Variant::Boolean(false),
            _ => return Err(format!("Nilai Boolean harus true/false, bukan '{t}'")),
        },
        "SByte" => Variant::SByte(t.parse().map_err(bad)?),
        "Byte" => Variant::Byte(t.parse().map_err(bad)?),
        "Int16" => Variant::Int16(t.parse().map_err(bad)?),
        "UInt16" => Variant::UInt16(t.parse().map_err(bad)?),
        "Int32" => Variant::Int32(t.parse().map_err(bad)?),
        "UInt32" => Variant::UInt32(t.parse().map_err(bad)?),
        "Int64" => Variant::Int64(t.parse().map_err(bad)?),
        "UInt64" => Variant::UInt64(t.parse().map_err(bad)?),
        "Float" => Variant::Float(t.parse().map_err(|_| format!("Nilai '{t}' bukan angka Float"))?),
        "Double" => Variant::Double(t.parse().map_err(|_| format!("Nilai '{t}' bukan angka Double"))?),
        "String" => Variant::from(s.to_string()),
        other => return Err(format!("Write untuk tipe '{other}' belum didukung.")),
    })
}

#[derive(Serialize, Debug)]
pub struct WriteResult {
    pub status: String,
    pub ok: bool,
    pub data_type: String,
}

async fn write_inner(session: &Session, node_id: &str, value: &str) -> Result<WriteResult, String> {
    let n = parse_node(node_id)?;
    let reads: Vec<ReadValueId> = [AttributeId::DataType, AttributeId::UserAccessLevel, AttributeId::NodeClass]
        .iter()
        .map(|a| ReadValueId { node_id: n.clone(), attribute_id: *a as u32, ..Default::default() })
        .collect();
    let r = session
        .read(&reads, TimestampsToReturn::Neither, 0.0)
        .await
        .map_err(|e| format!("Read atribut gagal: {e}"))?;
    // NodeClass dikirim sebagai Int32 enum; Variable = 2.
    let is_variable = match r.get(2).and_then(|d| d.value.as_ref()) {
        Some(Variant::Int32(c)) => *c == NodeClass::Variable as i32,
        Some(v) => v.to_string().trim().eq_ignore_ascii_case("variable"),
        None => false,
    };
    if !is_variable {
        return Err("Hanya node bertipe Variable yang bisa ditulis.".into());
    }
    let type_name = r.first().and_then(|d| d.value.as_ref()).map(|v| type_name(&v.to_string())).unwrap_or_default();
    let access = match r.get(1).and_then(|d| d.value.as_ref()) {
        Some(Variant::Byte(b)) => *b,
        _ => 0,
    };
    if access & 0x02 == 0 {
        return Err(format!(
            "Node tidak dapat ditulis oleh user ini (UserAccessLevel = 0x{access:02X}, bit CurrentWrite tidak aktif)."
        ));
    }
    let variant = parse_variant(&type_name, value)?;
    let wv = WriteValue {
        node_id: n,
        attribute_id: AttributeId::Value as u32,
        value: DataValue::value_only(variant),
        ..Default::default()
    };
    let res = session.write(&[wv]).await.map_err(|e| format!("Write gagal: {e}"))?;
    let st = res.first().copied().unwrap_or_default();
    Ok(WriteResult { status: st.to_string(), ok: st.is_good(), data_type: type_name })
}

#[tauri::command]
pub async fn opc_write(state: tauri::State<'_, OpcState>, node_id: String, value: String) -> Result<WriteResult, String> {
    let session = session_of(&state).await?;
    write_inner(&session, &node_id, &value).await
}

// ----------------------------------------------------------------------------
// Network scanner: cari OPC UA server pada rentang IP/port
// ----------------------------------------------------------------------------

#[derive(Serialize, Clone, Debug)]
pub struct ScanHit {
    pub host: String,
    pub port: u16,
    pub url: String,
    pub endpoints: Vec<OpcEndpoint>,
    pub error: Option<String>,
}

/// Mendukung: "192.168.1.10", "192.168.1.1-50", atau "192.168.1.0/24" (maks 1024 host).
pub(crate) fn expand_hosts(spec: &str) -> Result<Vec<String>, String> {
    let spec = spec.trim();
    let parse_v4 = |s: &str| -> Result<u32, String> {
        std::net::Ipv4Addr::from_str(s)
            .map(u32::from)
            .map_err(|_| format!("IP tidak valid: {s}"))
    };
    let hosts: Vec<u32> = if let Some((base, bits)) = spec.split_once('/') {
        let bits: u32 = bits.parse().map_err(|_| "CIDR tidak valid".to_string())?;
        if !(22..=32).contains(&bits) {
            return Err("CIDR dibatasi /22 sampai /32 (maks 1024 host).".into());
        }
        let ip = parse_v4(base)?;
        let mask = if bits == 0 { 0 } else { u32::MAX << (32 - bits) };
        let net = ip & mask;
        let count = 1u32 << (32 - bits);
        (0..count).map(|i| net + i).collect()
    } else if let Some((a, b)) = spec.split_once('-') {
        let start = parse_v4(a)?;
        let end = if b.contains('.') {
            parse_v4(b)?
        } else {
            let last: u32 = b.parse().map_err(|_| "Rentang tidak valid".to_string())?;
            (start & 0xFFFF_FF00) | last.min(255)
        };
        if end < start || end - start >= 1024 {
            return Err("Rentang tidak valid atau lebih dari 1024 host.".into());
        }
        (start..=end).collect()
    } else if std::net::Ipv4Addr::from_str(spec).is_ok() {
        vec![parse_v4(spec)?]
    } else if spec.is_empty() {
        return Err("Target kosong.".into());
    } else {
        return Ok(vec![spec.to_string()]); // hostname
    };
    Ok(hosts
        .into_iter()
        .map(|n| std::net::Ipv4Addr::from(n).to_string())
        .collect())
}

#[tauri::command]
pub async fn opc_scan(
    target: String,
    ports: Vec<u16>,
    connect_timeout_ms: u64,
) -> Result<Vec<ScanHit>, String> {
    let hosts = expand_hosts(&target)?;
    let ports: Vec<u16> = if ports.is_empty() { vec![4840] } else { ports };
    let sem = Arc::new(Semaphore::new(64));
    let tmo = Duration::from_millis(connect_timeout_ms.clamp(200, 5000));
    let mut tasks = Vec::new();

    for host in hosts {
        for &port in &ports {
            let sem = sem.clone();
            let host = host.clone();
            tasks.push(tokio::spawn(async move {
                let _p = sem.acquire().await.ok()?;
                let addr = format!("{host}:{port}");
                let open = matches!(
                    tokio::time::timeout(tmo, tokio::net::TcpStream::connect(&addr)).await,
                    Ok(Ok(_))
                );
                if !open {
                    return None;
                }
                let url = format!("opc.tcp://{host}:{port}");
                let res = tokio::time::timeout(Duration::from_secs(8), discover(&url)).await;
                let (endpoints, error) = match res {
                    Ok(Ok(eps)) => (eps.iter().map(endpoint_to_info).collect(), None),
                    Ok(Err(e)) => (Vec::new(), Some(e)),
                    Err(_) => (Vec::new(), Some("Port terbuka, discovery timeout".to_string())),
                };
                Some(ScanHit { host, port, url, endpoints, error })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expand() {
        assert_eq!(expand_hosts("10.0.0.1-3").unwrap().len(), 3);
        assert_eq!(expand_hosts("10.0.0.0/24").unwrap().len(), 256);
        assert!(expand_hosts("10.0.0.0/8").is_err());
    }

    // Membutuhkan tools/test_server.py berjalan di localhost:4840
    #[tokio::test]
    #[ignore = "butuh tools/test_server.py"]
    async fn scan_and_discover_local() {
        let hits = opc_scan("127.0.0.1".into(), vec![4840], 800).await.unwrap();
        println!("{hits:#?}");
        assert_eq!(hits.len(), 1);
        assert!(!hits[0].endpoints.is_empty());
    }
}

#[cfg(test)]
mod session_tests {
    use super::*;

    // Membutuhkan tools/test_server.py berjalan di localhost:4840
    #[tokio::test]
    #[ignore = "butuh tools/test_server.py"]
    async fn connect_browse_read() {
        let p = ConnectParams {
            url: "opc.tcp://127.0.0.1:4840/iot-scanner/test".into(),
            security_policy: "None".into(),
            security_mode: "None".into(),
            username: None,
            password: None,
            trust_server_cert: false,
        };
        let (session, handle) = connect_session(&p).await.unwrap();
        let root = browse_session(&session, None).await.unwrap();
        println!("ROOT: {:?}", root.iter().map(|n| &n.display_name).collect::<Vec<_>>());
        let plant = root.iter().find(|n| n.display_name == "Plant").expect("Plant");
        let vars = browse_session(&session, Some(plant.node_id.clone())).await.unwrap();
        println!("PLANT: {vars:#?}");
        let ids: Vec<String> = vars.iter().map(|v| v.node_id.clone()).collect();
        let vals = read_values_session(&session, ids).await.unwrap();
        println!("VALUES: {vals:#?}");
        assert!(vals.iter().any(|v| v.value.contains("Double") || v.value.contains('.')));
        let _ = session.disconnect().await;
        handle.abort();
    }
}

#[cfg(test)]
mod monitor_tests {
    use super::*;

    // Membutuhkan tools/test_server.py berjalan di localhost:4840
    #[tokio::test]
    #[ignore = "butuh tools/test_server.py"]
    async fn subscription_and_write() {
        let p = ConnectParams {
            url: "opc.tcp://127.0.0.1:4840/iot-scanner/test".into(),
            security_policy: "None".into(),
            security_mode: "None".into(),
            username: None,
            password: None,
            trust_server_cert: false,
        };
        let (session, handle) = connect_session(&p).await.unwrap();
        let mut mon = Monitor::default();
        let res = monitor_add_inner(&session, &mut mon, vec!["ns=2;i=5".into(), "ns=2;i=6".into(), "ns=9;i=999".into()], 200.0)
            .await
            .unwrap();
        println!("ADD: {res:#?}");
        assert!(res.iter().filter(|r| r.ok).count() == 2);
        assert!(res.iter().any(|r| r.node_id == "ns=9;i=999" && !r.ok));

        tokio::time::sleep(Duration::from_millis(2500)).await;
        let first = mon.values.lock().unwrap().get("ns=2;i=5").cloned().expect("notifikasi Counter");
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let second = mon.values.lock().unwrap().get("ns=2;i=5").cloned().unwrap();
        println!("Counter via subscription: {} -> {} ({})", first.value, second.value, second.data_type);
        assert_ne!(first.value, second.value, "nilai harus berubah lewat notifikasi");
        assert_eq!(second.data_type, "Int64");

        // Write ke Setpoint (writable), lalu cek notifikasi membawa nilai baru
        let w = write_inner(&session, "ns=2;i=6", "73.5").await.unwrap();
        println!("WRITE Setpoint: {w:?}");
        assert!(w.ok);
        tokio::time::sleep(Duration::from_millis(1200)).await;
        assert_eq!(mon.values.lock().unwrap().get("ns=2;i=6").unwrap().value, "73.5");

        // Temperature tidak writable -> ditolak sebelum dikirim
        let e = write_inner(&session, "ns=2;i=2", "1.0").await.unwrap_err();
        println!("WRITE Temperature: {e}");
        assert!(e.contains("tidak dapat ditulis"));
        // Tipe salah -> ditolak
        assert!(write_inner(&session, "ns=2;i=6", "abc").await.is_err());
        // Kembalikan nilai awal
        write_inner(&session, "ns=2;i=6", "50").await.unwrap();

        monitor_remove_inner(&session, &mut mon, "ns=2;i=5").await.unwrap();
        assert!(!mon.items.contains_key("ns=2;i=5"));
        let _ = session.disconnect().await;
        handle.abort();
    }
}
