import { Prefill, downloadJson, pollLoop } from "./common";
import { tb, tr, useLang } from "./i18n";
import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

interface OpcEndpoint {
  url: string;
  security_policy: string;
  security_mode: string;
  security_level: number;
  user_tokens: string[];
}
interface OpcNodeRef {
  node_id: string;
  browse_name: string;
  display_name: string;
  node_class: string;
  type_definition: string;
  has_children: boolean;
}
interface OpcAttribute {
  name: string;
  value: string;
}
interface OpcValue {
  node_id: string;
  value: string;
  data_type: string;
  status: string;
  source_timestamp: string;
  server_timestamp: string;
}
interface MonitorAddResult {
  node_id: string;
  ok: boolean;
  message: string;
  revised_sampling_ms: number;
}
interface WriteResult {
  status: string;
  ok: boolean;
  data_type: string;
}
interface ScanHit {
  host: string;
  port: number;
  url: string;
  endpoints: OpcEndpoint[];
  error?: string | null;
}

interface TreeNode extends OpcNodeRef {
  children?: TreeNode[];
  expanded?: boolean;
  loading?: boolean;
}

const toStr = (e: unknown) => (typeof e === "string" ? e : JSON.stringify(e));

function updateTree(
  nodes: TreeNode[],
  id: string,
  fn: (n: TreeNode) => TreeNode
): TreeNode[] {
  return nodes.map((n) =>
    n.node_id === id
      ? fn(n)
      : n.children
      ? { ...n, children: updateTree(n.children, id, fn) }
      : n
  );
}

const sameValue = (a: OpcValue | undefined, b: OpcValue) =>
  a !== undefined &&
  a.value === b.value &&
  a.status === b.status &&
  a.data_type === b.data_type &&
  a.source_timestamp === b.source_timestamp;

export default function OpcPanel({ toast, prefill }: { toast: (m: string) => void; prefill?: Prefill | null }) {
  const lang = useLang();
  const [sub, setSub] = useState<"connect" | "browser" | "monitor" | "scanner">("connect");

  // Connect
  const [url, setUrl] = useState("opc.tcp://localhost:4840");
  const [endpoints, setEndpoints] = useState<OpcEndpoint[]>([]);
  const [selEp, setSelEp] = useState(-1);
  const [policy, setPolicy] = useState("None");
  const [mode, setMode] = useState("None");
  const [useAuth, setUseAuth] = useState(false);
  const [user, setUser] = useState("");
  const [pass, setPass] = useState("");
  const [trustCert, setTrustCert] = useState(false);
  const [connected, setConnected] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  // Browser
  const [tree, setTree] = useState<TreeNode[]>([]);
  const [selected, setSelected] = useState<TreeNode | null>(null);
  const [attrs, setAttrs] = useState<OpcAttribute[]>([]);
  const [writeVal, setWriteVal] = useState("");
  const [writing, setWriting] = useState(false);
  const [confirmWrite, setConfirmWrite] = useState(false);
  // Batalkan konfirmasi bila node atau nilai berubah, agar yang dikonfirmasi = yang dikirim.
  useEffect(() => setConfirmWrite(false), [selected?.node_id, writeVal]);

  // Monitor
  const [watch, setWatch] = useState<string[]>([]);
  const [values, setValues] = useState<Record<string, OpcValue>>({});
  const [polling, setPolling] = useState(true);
  const [intervalMs, setIntervalMs] = useState(1000);
  const [manualNode, setManualNode] = useState("");
  const watchRef = useRef<string[]>([]);
  watchRef.current = watch;

  // Scanner
  const [scanTarget, setScanTarget] = useState("127.0.0.1");
  const [scanPorts, setScanPorts] = useState("4840,4841");
  const [scanning, setScanning] = useState(false);
  const [hits, setHits] = useState<ScanHit[] | null>(null);

  useEffect(() => {
    invoke<string | null>("opc_status").then(setConnected).catch(() => {});
  }, []);

  useEffect(() => {
    if (prefill) {
      setUrl(`opc.tcp://${prefill.host}:${prefill.port}`);
      setSub("connect");
    }
  }, [prefill]);

  useEffect(() => {
    // Nilai hanya terlihat di tab Monitor, jadi tab lain tidak perlu polling.
    if (!connected || !polling || sub !== "monitor") return;
    return pollLoop(async () => {
      if (watchRef.current.length === 0) return;
      try {
        const monRes = await invoke<OpcValue[]>("opc_monitor_values");
        const byId: Record<string, OpcValue> = {};
        for (const v of monRes) {
          if (v.value !== "" || v.status !== "") {
            byId[v.node_id] = v;
          }
        }
        const missing = watchRef.current.filter((id) => !byId[id]);
        if (missing.length > 0) {
          const readRes = await invoke<OpcValue[]>("opc_read_values", {
            nodeIds: missing,
          });
          for (const v of readRes) {
            byId[v.node_id] = v;
          }
        }
        setValues((prev) =>
          Object.values(byId).every((v) => sameValue(prev[v.node_id], v)) ? prev : { ...prev, ...byId }
        );
      } catch (e) {
        toast(toStr(e));
      }
    }, Math.max(200, intervalMs));
  }, [connected, polling, sub, intervalMs, toast]);

  const discover = async (target = url) => {
    setBusy(true);
    try {
      const eps = await invoke<OpcEndpoint[]>("opc_get_endpoints", { url: target });
      setEndpoints(eps);
      setSelEp(eps.length ? 0 : -1);
      if (eps.length) {
        setPolicy(eps[0].security_policy);
        setMode(eps[0].security_mode);
      }
      toast(tr(`${eps.length} endpoint ditemukan.`, `${eps.length} endpoint(s) found.`));
    } catch (e) {
      toast(toStr(e));
    } finally {
      setBusy(false);
    }
  };

  const connect = async () => {
    setBusy(true);
    try {
      const msg = await invoke<string>("opc_connect", {
        params: {
          url,
          security_policy: policy,
          security_mode: mode,
          username: useAuth ? user : null,
          password: useAuth ? pass : null,
          trust_server_cert: trustCert,
        },
      });
      setTrustCert(false);
      setConnected(url);
      toast(msg);
      const root = await invoke<OpcNodeRef[]>("opc_browse", { nodeId: null });
      setTree(root);
      setSub("browser");
    } catch (e) {
      toast(toStr(e));
    } finally {
      setBusy(false);
    }
  };

  const disconnect = async () => {
    await invoke("opc_disconnect");
    setConnected(null);
    setTree([]);
    setSelected(null);
    setAttrs([]);
    setWatch([]);
    setValues({});
    toast(tr("Terputus dari server.", "Disconnected from the server."));
  };

  const toggleNode = async (n: TreeNode) => {
    if (n.expanded) {
      setTree((t) => updateTree(t, n.node_id, (x) => ({ ...x, expanded: false })));
      return;
    }
    setTree((t) => updateTree(t, n.node_id, (x) => ({ ...x, loading: true })));
    try {
      const kids = await invoke<OpcNodeRef[]>("opc_browse", { nodeId: n.node_id });
      setTree((t) =>
        updateTree(t, n.node_id, (x) => ({
          ...x,
          children: kids,
          expanded: true,
          loading: false,
          has_children: kids.length > 0,
        }))
      );
    } catch (e) {
      setTree((t) => updateTree(t, n.node_id, (x) => ({ ...x, loading: false })));
      toast(toStr(e));
    }
  };

  const selectNode = async (n: TreeNode) => {
    setSelected(n);
    setWriteVal("");
    try {
      const a = await invoke<OpcAttribute[]>("opc_read_attributes", { nodeId: n.node_id });
      setAttrs(a);
      const valAttr = a.find((x) => x.name === "Value");
      if (valAttr) setWriteVal(valAttr.value);
    } catch (e) {
      setAttrs([]);
      toast(toStr(e));
    }
  };

  const handleWrite = async () => {
    if (!selected) return;
    setWriting(true);
    try {
      const res = await invoke<WriteResult>("opc_write", {
        nodeId: selected.node_id,
        value: writeVal,
      });
      toast(
        res.ok
          ? tr(`Write berhasil (${res.data_type}): ${res.status}`, `Write succeeded (${res.data_type}): ${res.status}`)
          : tr(`Write ditolak (${res.data_type}): ${res.status}`, `Write rejected (${res.data_type}): ${res.status}`)
      );
      const a = await invoke<OpcAttribute[]>("opc_read_attributes", {
        nodeId: selected.node_id,
      });
      setAttrs(a);
    } catch (e) {
      toast(toStr(e));
    } finally {
      setWriting(false);
    }
  };

  const addWatch = async (id: string) => {
    const cleanId = id.trim();
    if (!cleanId || watch.includes(cleanId)) return;
    if (connected) {
      try {
        const res = await invoke<MonitorAddResult[]>("opc_monitor_add", {
          nodeIds: [cleanId],
          samplingMs: intervalMs,
        });
        const item = res.find((r) => r.node_id === cleanId);
        if (item && !item.ok) {
          toast(tr(`Gagal monitor ${cleanId}: ${item.message}`, `Could not monitor ${cleanId}: ${item.message}`));
          return;
        }
        setWatch((prev) => (prev.includes(cleanId) ? prev : [...prev, cleanId]));
        toast(
          item
            ? tr(`Node ${cleanId} disubscribe (${item.revised_sampling_ms} ms).`, `Subscribed to node ${cleanId} (${item.revised_sampling_ms} ms).`)
            : tr(`Node ${cleanId} ditambahkan ke Monitor.`, `Node ${cleanId} added to Monitor.`)
        );
      } catch (e) {
        toast(toStr(e));
      }
    } else {
      setWatch((prev) => (prev.includes(cleanId) ? prev : [...prev, cleanId]));
      toast(tr(`Node ${cleanId} ditambahkan ke Monitor.`, `Node ${cleanId} added to Monitor.`));
    }
  };

  const removeWatch = async (id: string) => {
    setWatch((prev) => prev.filter((w) => w !== id));
    setValues((prev) => {
      const next = { ...prev };
      delete next[id];
      return next;
    });
    if (connected) {
      try {
        await invoke("opc_monitor_remove", { nodeId: id });
      } catch (e) {
        toast(toStr(e));
      }
    }
  };

  const runScan = async () => {
    setScanning(true);
    setHits(null);
    try {
      const ports = scanPorts
        .split(",")
        .map((p) => parseInt(p.trim(), 10))
        .filter((p) => p > 0 && p < 65536);
      const res = await invoke<ScanHit[]>("opc_scan", {
        target: scanTarget,
        ports,
        connectTimeoutMs: 800,
      });
      setHits(res);
      toast(tr(`Scan selesai: ${res.length} OPC UA server ditemukan.`, `Scan finished: ${res.length} OPC UA server(s) found.`));
    } catch (e) {
      toast(toStr(e));
    } finally {
      setScanning(false);
    }
  };

  const exportHits = () => {
    if (hits) downloadJson("iot-scanner-results.json", hits);
  };

  const renderTree = (nodes: TreeNode[], depth = 0): React.ReactNode =>
    nodes.map((n) => (
      <div key={n.node_id}>
        <div
          className={`tree-row ${selected?.node_id === n.node_id ? "selected-row" : ""}`}
          style={{ paddingLeft: 8 + depth * 16 }}
        >
          <button
            type="button"
            className="tree-toggle"
            disabled={!n.has_children}
            aria-expanded={n.has_children ? !!n.expanded : undefined}
            aria-label={`${n.expanded ? tr("Tutup", "Collapse") : tr("Buka", "Expand")} ${n.display_name}`}
            onClick={() => toggleNode(n)}
          >
            {n.has_children ? (n.loading ? "…" : n.expanded ? "▾" : "▸") : "•"}
          </button>
          <button
            type="button"
            className="tree-label"
            aria-pressed={selected?.node_id === n.node_id}
            onClick={() => selectNode(n)}
          >
            {n.display_name}
            <span className="node-class">{n.node_class}</span>
          </button>
        </div>
        {n.expanded && n.children && renderTree(n.children, depth + 1)}
      </div>
    ));

  // Address space bisa ribuan node: jangan bangun ulang saat mengetik nilai Write.
  const treeView = useMemo(() => renderTree(tree), [tree, selected?.node_id, lang]);

  return (
    <main className="main-content">
      <section className="card">
        <div className="card-header-row">
          <h2>
            OPC UA Client{" "}
            <span className={`badge ${connected ? "status-alive" : "status-idle"}`}>
              {connected ? tr(`Terhubung: ${connected}`, `Connected: ${connected}`) : tr("Tidak terhubung", "Not connected")}
            </span>
          </h2>
          <div className="preset-buttons">
            {(["connect", "browser", "monitor", "scanner"] as const).map((s) => (
              <button
                key={s}
                className={sub === s ? "btn-primary" : "btn-ghost"}
                onClick={() => setSub(s)}
              >
                {s === "connect"
                  ? "Connect"
                  : s === "browser"
                  ? "Address Space"
                  : s === "monitor"
                  ? `Monitor (${watch.length})`
                  : "Network Scanner"}
              </button>
            ))}
          </div>
        </div>

        {sub === "connect" && (
          <div className="grid-2-asymmetric" style={{ gridTemplateColumns: "1fr 1fr" }}>
            <div className="stack-form">
              <label className="field-label">Endpoint URL</label>
              <div className="url-bar" style={{ marginBottom: 0 }}>
                <input
                  type="text"
                  className="url-input"
                  value={url}
                  onChange={(e) => setUrl(e.target.value)}
                  placeholder="opc.tcp://host:4840"
                />
                <button className="btn-secondary" disabled={busy} onClick={() => discover()}>
                  Discover
                </button>
              </div>
              {endpoints.length > 0 && (
                <>
                  <label className="field-label">{tr("Endpoint tersedia (pilih security)", "Available endpoints (choose security)")}</label>
                  <select
                    value={selEp}
                    onChange={(e) => {
                      const i = Number(e.target.value);
                      setSelEp(i);
                      setPolicy(endpoints[i].security_policy);
                      setMode(endpoints[i].security_mode);
                    }}
                  >
                    {endpoints.map((ep, i) => (
                      <option key={i} value={i}>
                        {ep.security_policy} / {ep.security_mode} [{ep.user_tokens.join(", ")}]
                      </option>
                    ))}
                  </select>
                </>
              )}
              <div className="row-2">
                <div>
                  <label className="field-label">Security Policy</label>
                  <select value={policy} onChange={(e) => setPolicy(e.target.value)}>
                    {["None", "Basic128Rsa15", "Basic256", "Basic256Sha256", "Aes128_Sha256_RsaOaep", "Aes256_Sha256_RsaPss"].map((p) => (
                      <option key={p}>{p}</option>
                    ))}
                  </select>
                </div>
                <div>
                  <label className="field-label">Message Mode</label>
                  <select value={mode} onChange={(e) => setMode(e.target.value)}>
                    <option>None</option>
                    <option>Sign</option>
                    <option>SignAndEncrypt</option>
                  </select>
                </div>
              </div>
              <label className="checkbox-label">
                <input
                  type="checkbox"
                  checked={useAuth}
                  onChange={(e) => setUseAuth(e.target.checked)}
                />
                {tr("Autentikasi Username / Password (default: Anonymous)", "Username / password authentication (default: Anonymous)")}
              </label>
              {useAuth && (
                <div className="row-2">
                  <input
                    type="text"
                    placeholder="Username"
                    value={user}
                    onChange={(e) => setUser(e.target.value)}
                  />
                  <input
                    type="password"
                    placeholder="Password"
                    value={pass}
                    onChange={(e) => setPass(e.target.value)}
                  />
                </div>
              )}
              {useAuth && policy === "None" && (
                <p className="help-text">
                  {tr(<>Peringatan: Security Policy "None" mengirim login tanpa enkripsi kanal. Pilih endpoint Sign/SignAndEncrypt bila server mendukung.</>, <>Warning: Security Policy "None" sends the login without channel encryption. Choose a Sign/SignAndEncrypt endpoint if the server supports it.</>)}
                </p>
              )}
              {policy !== "None" && (
                <label className="checkbox-label">
                  <input
                    type="checkbox"
                    checked={trustCert}
                    onChange={(e) => setTrustCert(e.target.checked)}
                  />
                  {tr("Percayai sertifikat server ini (hanya bila Anda yakin server-nya benar)", "Trust this server certificate (only if you are sure it is the right server)")}
                </label>
              )}
              <div className="preset-buttons">
                <button className="btn-primary" disabled={busy} onClick={connect}>
                  {busy ? tr("Memproses...", "Working...") : "Connect"}
                </button>
                <button className="btn-danger" disabled={!connected} onClick={disconnect}>
                  Disconnect
                </button>
              </div>
            </div>
            <div className="empty-state" style={{ textAlign: "left" }}>
              <strong>{tr("Cara pakai", "How to use")}</strong>
              <ol>
                <li>{tr(<>Masukkan URL server (<code>opc.tcp://host:4840</code>), klik <b>Discover</b>.</>, <>Enter the server URL (<code>opc.tcp://host:4840</code>) and click <b>Discover</b>.</>)}</li>
                <li>{tr("Pilih endpoint dan mode keamanan, isi login bila perlu.", "Choose an endpoint and security mode, and fill in the login if needed.")}</li>
                <li>{tr(<>Klik <b>Connect</b>, lalu jelajahi tab <b>Address Space</b>.</>, <>Click <b>Connect</b>, then explore the <b>Address Space</b> tab.</>)}</li>
              </ol>
              <p className="help-text">
                {tr(<>Untuk endpoint Sign/SignAndEncrypt, sertifikat server yang belum dikenal ditolak pada koneksi pertama. Centang "Percayai sertifikat server ini" hanya untuk server yang Anda kenali; setelah itu sertifikatnya disimpan dan dipakai untuk koneksi berikutnya. Gunakan hanya pada server milik Anda atau yang Anda punya izin untuk mengujinya.</>, <>On Sign/SignAndEncrypt endpoints, an unknown server certificate is rejected on the first connection. Tick "Trust this server certificate" only for servers you recognize; the certificate is then stored and used for later connections. Use this only on servers you own or have permission to test.</>)}
              </p>
            </div>
          </div>
        )}

        {sub === "browser" &&
          (!connected ? (
            <div className="empty-state">{tr("Hubungkan ke server terlebih dahulu.", "Connect to a server first.")}</div>
          ) : (
            <div className="results-split">
              <div className="headers-list" style={{ maxHeight: 520 }}>
                {treeView}
              </div>
              <div>
                {selected ? (
                  <>
                    <div className="card-header-row">
                      <h3>{selected.display_name}</h3>
                      <button className="btn-primary btn-xs" onClick={() => addWatch(selected.node_id)}>
                        + Monitor
                      </button>
                    </div>
                    <div className="table-wrapper">
                      <table className="ua-table">
                        <tbody>
                          {attrs.map((a) => (
                            <tr key={a.name}>
                              <th>{a.name}</th>
                              <td className="mono-small">{a.value}</td>
                            </tr>
                          ))}
                        </tbody>
                      </table>
                    </div>
                    {selected.node_class === "Variable" && (
                      <div className="url-bar" style={{ marginTop: 10 }}>
                        <input
                          type="text"
                          className="url-input"
                          placeholder={tr("Nilai baru (Write Value)...", "New value (Write Value)...")}
                          value={writeVal}
                          onChange={(e) => setWriteVal(e.target.value)}
                        />
                        <button
                          className="btn-secondary"
                          disabled={writing || confirmWrite}
                          onClick={() => setConfirmWrite(true)}
                        >
                          {writing ? tr("Menulis...", "Writing...") : "Write Value"}
                        </button>
                      </div>
                    )}
                    {selected.node_class === "Variable" && confirmWrite && (
                      <div className="url-bar" style={{ marginTop: 6, alignItems: "center", gap: 8 }}>
                        <span className="help-text" style={{ flex: 1 }}>
                          {tr(<>Tulis <b>"{writeVal}"</b> ke node <code>{selected.node_id}</code> di{" "} {connected}? Perubahan langsung berlaku pada perangkat.</>, <>Write <b>"{writeVal}"</b> to node <code>{selected.node_id}</code> on {connected}? The change takes effect on the device immediately.</>)}
                        </span>
                        <button
                          className="btn-danger"
                          onClick={() => {
                            setConfirmWrite(false);
                            handleWrite();
                          }}
                        >
                          {tr("Ya, tulis", "Yes, write")}
                        </button>
                        <button className="btn-ghost" onClick={() => setConfirmWrite(false)}>
                          {tr("Batal", "Cancel")}
                        </button>
                      </div>
                    )}
                  </>
                ) : (
                  <div className="empty-state">{tr("Pilih node untuk melihat atributnya.", "Select a node to see its attributes.")}</div>
                )}
              </div>
            </div>
          ))}

        {sub === "monitor" &&
          (!connected ? (
            <div className="empty-state">{tr("Hubungkan ke server terlebih dahulu.", "Connect to a server first.")}</div>
          ) : (
            <>
              <div className="url-bar">
                <input
                  type="text"
                  className="url-input"
                  placeholder={tr("NodeId manual, contoh: ns=2;s=Temperature atau i=2258", "Manual NodeId, e.g. ns=2;s=Temperature or i=2258")}
                  value={manualNode}
                  onChange={(e) => setManualNode(e.target.value)}
                />
                <button
                  className="btn-secondary"
                  onClick={() => {
                    addWatch(manualNode);
                    setManualNode("");
                  }}
                >
                  {tr("Tambah", "Add")}
                </button>
                <input
                  type="number"
                  style={{ width: 110 }}
                  value={intervalMs}
                  min={200}
                  step={100}
                  onChange={(e) => setIntervalMs(Number(e.target.value))}
                />
                <button className="btn-ghost" onClick={() => setPolling(!polling)}>
                  {polling ? tr("Jeda", "Pause") : tr("Lanjutkan", "Resume")}
                </button>
              </div>
              {watch.length === 0 ? (
                <div className="empty-state">
                  {tr("Belum ada node. Tambahkan dari tab Address Space (tombol + Monitor).", "No nodes yet. Add them from the Address Space tab (+ Monitor button).")}
                </div>
              ) : (
                <div className="table-wrapper">
                  <table className="ua-table">
                    <thead>
                      <tr>
                        <th>NodeId</th>
                        <th>Value</th>
                        <th>DataType</th>
                        <th>Status</th>
                        <th>Source Time</th>
                        <th></th>
                      </tr>
                    </thead>
                    <tbody>
                      {watch.map((id) => {
                        const v = values[id];
                        return (
                          <tr key={id}>
                            <td className="mono-small">{id}</td>
                            <td><strong>{v?.value ?? "…"}</strong></td>
                            <td className="mono-small">{v?.data_type}</td>
                            <td>{v?.status}</td>
                            <td className="mono-small">{v?.source_timestamp}</td>
                            <td>
                              <button
                                className="btn-xs btn-danger"
                                onClick={() => removeWatch(id)}
                              >
                                {tr("Hapus", "Remove")}
                              </button>
                            </td>
                          </tr>
                        );
                      })}
                    </tbody>
                  </table>
                </div>
              )}
            </>
          ))}

        {sub === "scanner" && (
          <>
            <p className="help-text">
              {tr(<>Memindai port OPC UA, lalu menjalankan GetEndpoints pada port yang terbuka. Target: IP tunggal, rentang (<code>192.168.1.1-50</code>), atau CIDR (<code>/22</code>–<code>/32</code>). Pindai hanya jaringan milik Anda atau yang Anda punya izin tertulis.</>, <>Scans OPC UA ports, then runs GetEndpoints on the open ones. Target: a single IP, a range (<code>192.168.1.1-50</code>) or CIDR (<code>/22</code>–<code>/32</code>). Scan only networks you own or have written permission to test.</>)}
            </p>
            <div className="url-bar">
              <input
                type="text"
                className="url-input"
                value={scanTarget}
                onChange={(e) => setScanTarget(e.target.value)}
              />
              <input
                type="text"
                style={{ width: 180 }}
                value={scanPorts}
                onChange={(e) => setScanPorts(e.target.value)}
                placeholder="4840,4841"
              />
              <button className="btn-primary" disabled={scanning} onClick={runScan}>
                {scanning ? tr("Memindai...", "Scanning...") : tr("Mulai Scan", "Start Scan")}
              </button>
              <button className="btn-ghost" disabled={!hits?.length} onClick={exportHits}>
                Export JSON
              </button>
            </div>
            {hits && hits.length === 0 && (
              <div className="empty-state">{tr("Tidak ada OPC UA server ditemukan.", "No OPC UA servers found.")}</div>
            )}
            {hits?.map((h) => (
              <div key={h.url} className="subcard" style={{ marginBottom: 10 }}>
                <div className="card-header-row">
                  <strong className="mono-small">{h.url}</strong>
                  <button
                    className="btn-xs btn-primary"
                    onClick={() => {
                      setUrl(h.url);
                      setEndpoints(h.endpoints);
                      setSelEp(h.endpoints.length ? 0 : -1);
                      if (h.endpoints.length) {
                        setPolicy(h.endpoints[0].security_policy);
                        setMode(h.endpoints[0].security_mode);
                      }
                      setSub("connect");
                    }}
                  >
                    {tr("Pakai untuk Connect", "Use for Connect")}
                  </button>
                </div>
                {h.error && <div className="error-box">{tb(h.error)}</div>}
                {h.endpoints.map((ep, i) => (
                  <div key={i} className="mono-small">
                    {ep.security_policy} / {ep.security_mode} — auth: {ep.user_tokens.join(", ")}
                  </div>
                ))}
              </div>
            ))}
          </>
        )}
      </section>
    </main>
  );
}
