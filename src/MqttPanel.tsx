import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Prefill, fmtTime, toStr } from "./common";

interface MqttMessage {
  seq: number;
  ts_ms: number;
  topic: string;
  payload: string;
  is_text: boolean;
  size: number;
  qos: number;
  retain: boolean;
}
interface MqttPoll {
  connected: boolean;
  label: string;
  error?: string | null;
  messages: MqttMessage[];
  subscriptions: [string, number][];
}
interface ProbeResult {
  accepted: boolean;
  anonymous: boolean;
  message: string;
  broker_version?: string | null;
  topics: { topic: string; sample: string; retained: boolean }[];
}
interface TopicInfo {
  payload: string;
  count: number;
  ts_ms: number;
  qos: number;
  retain: boolean;
}

export default function MqttPanel({
  toast,
  prefill,
}: {
  toast: (m: string) => void;
  prefill: Prefill | null;
}) {
  const [host, setHost] = useState("127.0.0.1");
  const [port, setPort] = useState(1883);
  const [clientId, setClientId] = useState("");
  const [user, setUser] = useState("");
  const [pass, setPass] = useState("");
  const [tls, setTls] = useState(false);
  const [busy, setBusy] = useState(false);

  const [status, setStatus] = useState<{ connected: boolean; label: string; error?: string | null } | null>(null);
  const [subs, setSubs] = useState<[string, number][]>([]);
  const [messages, setMessages] = useState<MqttMessage[]>([]);
  const [topics, setTopics] = useState<Record<string, TopicInfo>>({});
  const [view, setView] = useState<"topics" | "log">("topics");
  const [filter, setFilter] = useState("");
  const [paused, setPaused] = useState(false);
  const pausedRef = useRef(false);
  pausedRef.current = paused;
  const lastSeq = useRef(0);

  const [subTopic, setSubTopic] = useState("#");
  const [subQos, setSubQos] = useState(0);
  const [pubTopic, setPubTopic] = useState("iot/test");
  const [pubPayload, setPubPayload] = useState("");
  const [pubQos, setPubQos] = useState(0);
  const [pubRetain, setPubRetain] = useState(false);
  const [confirmPub, setConfirmPub] = useState(false);
  useEffect(() => setConfirmPub(false), [pubTopic, pubPayload, pubQos, pubRetain]);

  const [probing, setProbing] = useState(false);
  const [probe, setProbe] = useState<ProbeResult | null>(null);

  useEffect(() => {
    if (prefill) {
      setHost(prefill.host);
      setPort(prefill.port);
      setTls(prefill.port === 8883);
    }
  }, [prefill]);

  useEffect(() => {
    const t = setInterval(async () => {
      try {
        const r = await invoke<MqttPoll | null>("mqtt_poll", { since: lastSeq.current });
        if (!r) {
          setStatus(null);
          setSubs([]);
          return;
        }
        setStatus({ connected: r.connected, label: r.label, error: r.error });
        setSubs(r.subscriptions);
        if (r.messages.length && !pausedRef.current) {
          lastSeq.current = r.messages[r.messages.length - 1].seq;
          setMessages((prev) => [...prev, ...r.messages].slice(-1000));
          setTopics((prev) => {
            const next = { ...prev };
            for (const m of r.messages) {
              const old = next[m.topic];
              next[m.topic] = {
                payload: m.payload,
                count: (old?.count ?? 0) + 1,
                ts_ms: m.ts_ms,
                qos: m.qos,
                retain: m.retain,
              };
            }
            return next;
          });
        }
      } catch {
        /* abaikan error polling sesaat */
      }
    }, 500);
    return () => clearInterval(t);
  }, []);

  const params = () => ({
    host,
    port,
    client_id: clientId,
    username: user || null,
    password: pass || null,
    tls,
    keep_alive_s: 30,
  });

  const connect = async () => {
    setBusy(true);
    try {
      const msg = await invoke<string>("mqtt_connect", { params: params() });
      lastSeq.current = 0;
      setMessages([]);
      setTopics({});
      toast(msg);
    } catch (e) {
      toast(toStr(e));
    } finally {
      setBusy(false);
    }
  };

  const disconnect = async () => {
    await invoke("mqtt_disconnect");
    setStatus(null);
    toast("Terputus dari broker.");
  };

  const subscribe = async () => {
    try {
      await invoke("mqtt_subscribe", { topic: subTopic, qos: subQos });
    } catch (e) {
      toast(toStr(e));
    }
  };

  const unsubscribe = async (t: string) => {
    try {
      await invoke("mqtt_unsubscribe", { topic: t });
    } catch (e) {
      toast(toStr(e));
    }
  };

  const publish = async () => {
    try {
      await invoke("mqtt_publish", { topic: pubTopic, payload: pubPayload, qos: pubQos, retain: pubRetain });
      toast(`Dipublikasikan ke ${pubTopic}`);
    } catch (e) {
      toast(toStr(e));
    }
  };

  const runProbe = async () => {
    setProbing(true);
    setProbe(null);
    try {
      setProbe(await invoke<ProbeResult>("mqtt_probe", { params: params(), listenMs: 4000 }));
    } catch (e) {
      toast(toStr(e));
    } finally {
      setProbing(false);
    }
  };

  const q = filter.trim().toLowerCase();
  const shownMessages = messages
    .filter((m) => !q || m.topic.toLowerCase().includes(q) || m.payload.toLowerCase().includes(q))
    .slice(-300)
    .reverse();
  const shownTopics = Object.entries(topics)
    .filter(([t, i]) => !q || t.toLowerCase().includes(q) || i.payload.toLowerCase().includes(q))
    .sort((a, b) => a[0].localeCompare(b[0]));

  return (
    <main className="main-content">
      <section className="card">
        <div className="card-header-row">
          <h2>
            MQTT Client{" "}
            <span className={`badge ${status?.connected ? "status-alive" : status ? "status-warn" : "status-dead"}`}>
              {status ? (status.connected ? `Terhubung: ${status.label}` : "Menyambung ulang...") : "Tidak terhubung"}
            </span>
          </h2>
        </div>
        {status?.error && !status.connected && <div className="error-box">{status.error}</div>}

        <div className="grid-3">
          <div className="subcard">
            <h3>Broker</h3>
            <div className="row-2">
              <div>
                <label className="field-label">Host</label>
                <input type="text" value={host} onChange={(e) => setHost(e.target.value)} />
              </div>
              <div>
                <label className="field-label">Port</label>
                <input type="number" value={port} onChange={(e) => setPort(Number(e.target.value))} />
              </div>
            </div>
            <div className="row-2">
              <div>
                <label className="field-label">Username (opsional)</label>
                <input type="text" value={user} onChange={(e) => setUser(e.target.value)} />
              </div>
              <div>
                <label className="field-label">Password</label>
                <input type="password" value={pass} onChange={(e) => setPass(e.target.value)} />
              </div>
            </div>
            <label className="field-label">Client ID (kosong = otomatis)</label>
            <input type="text" value={clientId} onChange={(e) => setClientId(e.target.value)} />
            <label className="checkbox-label">
              <input type="checkbox" checked={tls} onChange={(e) => setTls(e.target.checked)} />
              TLS (umumnya port 8883)
            </label>
            <div className="preset-buttons">
              <button className="btn-primary" disabled={busy} onClick={connect}>
                {busy ? "Menghubungkan..." : "Connect"}
              </button>
              <button className="btn-danger" disabled={!status} onClick={disconnect}>
                Disconnect
              </button>
              <button className="btn-secondary" disabled={probing} onClick={runProbe}>
                {probing ? "Menguji..." : "Uji Broker"}
              </button>
            </div>
          </div>

          <div className="subcard">
            <h3>Subscribe</h3>
            <div className="url-bar" style={{ marginBottom: 0 }}>
              <input type="text" className="url-input" value={subTopic} onChange={(e) => setSubTopic(e.target.value)} placeholder="topic/+/sensor atau #" />
              <select style={{ width: 80 }} value={subQos} onChange={(e) => setSubQos(Number(e.target.value))}>
                <option value={0}>QoS 0</option>
                <option value={1}>QoS 1</option>
                <option value={2}>QoS 2</option>
              </select>
              <button className="btn-primary" disabled={!status} onClick={subscribe}>
                +
              </button>
            </div>
            <div className="sim-mini-badges">
              {subs.length === 0 && <span>Belum ada subscription</span>}
              {subs.map(([t, qos]) => (
                <span key={t}>
                  {t} (QoS {qos}){" "}
                  <a style={{ cursor: "pointer", color: "#fca5a5" }} onClick={() => unsubscribe(t)}>
                    ✕
                  </a>
                </span>
              ))}
            </div>
          </div>

          <div className="subcard">
            <h3>Publish</h3>
            <input type="text" value={pubTopic} onChange={(e) => setPubTopic(e.target.value)} placeholder="topic" />
            <textarea rows={2} className="code-textarea" value={pubPayload} onChange={(e) => setPubPayload(e.target.value)} placeholder="payload" />
            <div className="sim-toggle-row">
              <select style={{ width: 90 }} value={pubQos} onChange={(e) => setPubQos(Number(e.target.value))}>
                <option value={0}>QoS 0</option>
                <option value={1}>QoS 1</option>
                <option value={2}>QoS 2</option>
              </select>
              <label className="checkbox-label">
                <input type="checkbox" checked={pubRetain} onChange={(e) => setPubRetain(e.target.checked)} />
                Retain
              </label>
              <button
                className="btn-primary"
                disabled={!status || confirmPub}
                onClick={() => (pubRetain ? setConfirmPub(true) : publish())}
              >
                Publish
              </button>
            </div>
            {confirmPub && (
              <div className="url-bar" style={{ marginTop: 6, alignItems: "center", gap: 8 }}>
                <span className="help-text" style={{ flex: 1 }}>
                  Publish dengan <b>Retain</b> ke <code>{pubTopic}</code>? Pesan akan disimpan broker dan
                  diterima setiap subscriber baru sampai ditimpa.
                </span>
                <button
                  className="btn-danger"
                  onClick={() => {
                    setConfirmPub(false);
                    publish();
                  }}
                >
                  Ya, publish
                </button>
                <button className="btn-ghost" onClick={() => setConfirmPub(false)}>
                  Batal
                </button>
              </div>
            )}
          </div>
        </div>

        {probe && (
          <div className="subcard" style={{ marginTop: 12 }}>
            <div className="card-header-row">
              <h3>Hasil Uji Broker</h3>
              <span className={`badge ${probe.accepted ? (probe.anonymous ? "status-warn" : "status-alive") : "status-dead"}`}>
                {probe.accepted ? (probe.anonymous ? "Anonim diterima" : "Login diterima") : "Ditolak / gagal"}
              </span>
            </div>
            <div>{probe.message}</div>
            {probe.broker_version && <div className="mono-small">Versi broker: {probe.broker_version}</div>}
            {probe.accepted && probe.anonymous && (
              <div className="help-text">
                Broker menerima koneksi tanpa autentikasi. Pada lingkungan produksi ini sebaiknya dinonaktifkan.
              </div>
            )}
            <div className="headers-list" style={{ maxHeight: 160 }}>
              {probe.topics.map((t) => (
                <div key={t.topic} className="header-line">
                  <span className="header-key">{t.topic}</span> <span className="header-val">= {t.sample}</span>
                  {t.retained && <span className="badge status-warn" style={{ marginLeft: 6 }}>retained</span>}
                </div>
              ))}
            </div>
          </div>
        )}
      </section>

      <section className="card">
        <div className="card-header-row">
          <div className="preset-buttons">
            <button className={view === "topics" ? "btn-primary" : "btn-ghost"} onClick={() => setView("topics")}>
              Topik ({Object.keys(topics).length})
            </button>
            <button className={view === "log" ? "btn-primary" : "btn-ghost"} onClick={() => setView("log")}>
              Log Pesan ({messages.length})
            </button>
          </div>
          <div className="filter-bar">
            <input type="text" placeholder="Filter topic / payload..." value={filter} onChange={(e) => setFilter(e.target.value)} />
            <button className="btn-ghost" onClick={() => setPaused(!paused)}>
              {paused ? "Resume" : "Pause"}
            </button>
            <button
              className="btn-ghost"
              onClick={async () => {
                setMessages([]);
                setTopics({});
                await invoke("mqtt_clear").catch(() => {});
              }}
            >
              Bersihkan
            </button>
          </div>
        </div>
        {view === "topics" ? (
          shownTopics.length === 0 ? (
            <div className="empty-state">Belum ada pesan. Connect lalu subscribe ke topic (mis. <code>#</code>).</div>
          ) : (
            <div className="table-wrapper">
              <table className="ua-table">
                <thead>
                  <tr>
                    <th>Topic</th>
                    <th>Nilai Terakhir</th>
                    <th>Jumlah</th>
                    <th>Waktu</th>
                  </tr>
                </thead>
                <tbody>
                  {shownTopics.map(([t, i]) => (
                    <tr key={t} className="clickable-row" onClick={() => setPubTopic(t)}>
                      <td className="mono-small">
                        {t} {i.retain && <span className="badge status-warn">retain</span>}
                      </td>
                      <td>
                        <strong>{i.payload.slice(0, 160)}</strong>
                      </td>
                      <td>{i.count}</td>
                      <td className="mono-small">{fmtTime(i.ts_ms)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )
        ) : shownMessages.length === 0 ? (
          <div className="empty-state">Belum ada pesan.</div>
        ) : (
          <div className="table-wrapper" style={{ maxHeight: 420, overflowY: "auto" }}>
            <table className="ua-table">
              <thead>
                <tr>
                  <th>Waktu</th>
                  <th>Topic</th>
                  <th>Payload</th>
                  <th>QoS</th>
                  <th>Ukuran</th>
                </tr>
              </thead>
              <tbody>
                {shownMessages.map((m) => (
                  <tr key={m.seq}>
                    <td className="mono-small">{fmtTime(m.ts_ms)}</td>
                    <td className="mono-small">
                      {m.topic} {m.retain && <span className="badge status-warn">retain</span>}
                    </td>
                    <td className={m.is_text ? "" : "mono-small"} title={m.payload}>
                      {m.payload.slice(0, 200)}
                      {!m.is_text && " (binary)"}
                    </td>
                    <td>{m.qos}</td>
                    <td>{m.size} B</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </section>
    </main>
  );
}
