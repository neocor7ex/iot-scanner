import { memo, useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Prefill, fmtTime, pollLoop, toStr } from "./common";
import { tb, tr, useLang } from "./i18n";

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

/** Jumlah pesan maksimal per polling; sisanya diambil pada putaran berikutnya. */
const BATCH = 1000;
/** Baris topik yang digambar sekaligus. */
const MAX_TOPIC_ROWS = 500;
const collator = new Intl.Collator();

const TopicRow = memo(function TopicRow({
  topic,
  info,
  onPick,
}: {
  topic: string;
  info: TopicInfo;
  onPick: (t: string) => void;
}) {
  useLang();
  return (
    <tr className="clickable-row" onClick={() => onPick(topic)}>
      <td className="mono-small">
        <button type="button" className="cell-btn" title={tr("Pakai sebagai topic publish", "Use as publish topic")}>
          {topic}
        </button>{" "}
        {info.retain && <span className="badge status-warn">retain</span>}
      </td>
      <td>
        <strong>{info.payload.slice(0, 160)}</strong>
      </td>
      <td>{info.count}</td>
      <td className="mono-small">{fmtTime(info.ts_ms)}</td>
    </tr>
  );
});

const LogRow = memo(function LogRow({ m }: { m: MqttMessage }) {
  return (
    <tr>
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
  );
});

/** Dipisah dari panel supaya mengetik di form tidak menggambar ulang ratusan baris. */
const MessageView = memo(function MessageView({
  view,
  topics,
  messages,
  filter,
  onPick,
}: {
  view: "topics" | "log";
  topics: Record<string, TopicInfo>;
  messages: MqttMessage[];
  filter: string;
  onPick: (t: string) => void;
}) {
  useLang();
  const q = filter.trim().toLowerCase();
  const shownTopics = useMemo(
    () =>
      view !== "topics"
        ? []
        : Object.entries(topics)
            .filter(([t, i]) => !q || t.toLowerCase().includes(q) || i.payload.toLowerCase().includes(q))
            .sort((a, b) => collator.compare(a[0], b[0])),
    [view, topics, q]
  );
  const shownMessages = useMemo(
    () =>
      view !== "log"
        ? []
        : messages
            .filter((m) => !q || m.topic.toLowerCase().includes(q) || m.payload.toLowerCase().includes(q))
            .slice(-300)
            .reverse(),
    [view, messages, q]
  );

  if (view === "topics") {
    if (shownTopics.length === 0) {
      return (
        <div className="empty-state">
          {tr(<>Belum ada pesan. Connect lalu subscribe ke topic (mis. <code>#</code>).</>, <>No messages yet. Connect, then subscribe to a topic (e.g. <code>#</code>).</>)}
        </div>
      );
    }
    return (
      <>
        <div className="table-wrapper">
          <table className="ua-table">
            <thead>
              <tr>
                <th>Topic</th>
                <th>{tr("Nilai Terakhir", "Last Value")}</th>
                <th>{tr("Jumlah", "Count")}</th>
                <th>{tr("Waktu", "Time")}</th>
              </tr>
            </thead>
            <tbody>
              {shownTopics.slice(0, MAX_TOPIC_ROWS).map(([t, i]) => (
                <TopicRow key={t} topic={t} info={i} onPick={onPick} />
              ))}
            </tbody>
          </table>
        </div>
        {shownTopics.length > MAX_TOPIC_ROWS && (
          <p className="help-text">
            {tr(<>Menampilkan {MAX_TOPIC_ROWS} dari {shownTopics.length} topik. Gunakan filter untuk mempersempit.</>, <>Showing {MAX_TOPIC_ROWS} of {shownTopics.length} topics. Use the filter to narrow them down.</>)}
          </p>
        )}
      </>
    );
  }
  if (shownMessages.length === 0) return <div className="empty-state">{tr("Belum ada pesan.", "No messages yet.")}</div>;
  return (
    <div className="table-wrapper" style={{ maxHeight: 420, overflowY: "auto" }}>
      <table className="ua-table">
        <thead>
          <tr>
            <th>{tr("Waktu", "Time")}</th>
            <th>Topic</th>
            <th>Payload</th>
            <th>QoS</th>
            <th>{tr("Ukuran", "Size")}</th>
          </tr>
        </thead>
        <tbody>
          {shownMessages.map((m) => (
            <LogRow key={m.seq} m={m} />
          ))}
        </tbody>
      </table>
    </div>
  );
});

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
    return pollLoop(async () => {
      try {
        // Saat Pause pesan tetap tersimpan di backend; cukup minta statusnya saja.
        const limit = pausedRef.current ? 0 : BATCH;
        const r = await invoke<MqttPoll | null>("mqtt_poll", { since: lastSeq.current, limit });
        if (!r) {
          setStatus(null);
          setSubs((prev) => (prev.length ? [] : prev));
          return;
        }
        // Pertahankan objek lama bila isinya sama supaya React tidak menggambar ulang.
        setStatus((prev) =>
          prev && prev.connected === r.connected && prev.label === r.label && prev.error === r.error
            ? prev
            : { connected: r.connected, label: r.label, error: r.error }
        );
        setSubs((prev) =>
          prev.length === r.subscriptions.length &&
          prev.every((s, i) => s[0] === r.subscriptions[i][0] && s[1] === r.subscriptions[i][1])
            ? prev
            : r.subscriptions
        );
        if (r.messages.length) {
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
          if (r.messages.length === BATCH) return 100; // masih ada antrean
        }
      } catch {
        /* abaikan error polling sesaat */
      }
    }, 500);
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
    toast(tr("Terputus dari broker.", "Disconnected from the broker."));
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
      toast(tr(`Dipublikasikan ke ${pubTopic}`, `Published to ${pubTopic}`));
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

  const topicCount = useMemo(() => Object.keys(topics).length, [topics]);

  return (
    <main className="main-content">
      <section className="card">
        <div className="card-header-row">
          <h2>
            MQTT Client{" "}
            <span className={`badge ${status?.connected ? "status-alive" : status ? "status-warn" : "status-idle"}`}>
              {status ? (status.connected ? tr(`Terhubung: ${status.label}`, `Connected: ${status.label}`) : tr("Menyambung ulang...", "Reconnecting...")) : tr("Tidak terhubung", "Not connected")}
            </span>
          </h2>
        </div>
        {status?.error && !status.connected && <div className="error-box">{tb(status.error)}</div>}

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
                <label className="field-label">{tr("Username (opsional)", "Username (optional)")}</label>
                <input type="text" value={user} onChange={(e) => setUser(e.target.value)} />
              </div>
              <div>
                <label className="field-label">Password</label>
                <input type="password" value={pass} onChange={(e) => setPass(e.target.value)} />
              </div>
            </div>
            <label className="field-label">{tr("Client ID (kosong = otomatis)", "Client ID (empty = automatic)")}</label>
            <input type="text" value={clientId} onChange={(e) => setClientId(e.target.value)} />
            <label className="checkbox-label">
              <input type="checkbox" checked={tls} onChange={(e) => setTls(e.target.checked)} />
              {tr("TLS (umumnya port 8883)", "TLS (usually port 8883)")}
            </label>
            <div className="preset-buttons">
              <button className="btn-primary" disabled={busy} onClick={connect}>
                {busy ? tr("Menghubungkan...", "Connecting...") : "Connect"}
              </button>
              <button className="btn-danger" disabled={!status} onClick={disconnect}>
                Disconnect
              </button>
              <button className="btn-secondary" disabled={probing} onClick={runProbe}>
                {probing ? tr("Menguji...", "Testing...") : tr("Uji Broker", "Test Broker")}
              </button>
            </div>
          </div>

          <div className="subcard">
            <h3>Subscribe</h3>
            <div className="url-bar" style={{ marginBottom: 0 }}>
              <input type="text" className="url-input" value={subTopic} onChange={(e) => setSubTopic(e.target.value)} placeholder={tr("topic/+/sensor atau #", "topic/+/sensor or #")} />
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
              {subs.length === 0 && <span>{tr("Belum ada subscription", "No subscriptions yet")}</span>}
              {subs.map(([t, qos]) => (
                <span key={t} className="sub-chip">
                  {t} (QoS {qos})
                  <button type="button" aria-label={tr(`Berhenti subscribe ${t}`, `Unsubscribe from ${t}`)} title="Unsubscribe" onClick={() => unsubscribe(t)}>
                    ✕
                  </button>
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
                  {tr(<>Publish dengan <b>Retain</b> ke <code>{pubTopic}</code>? Pesan akan disimpan broker dan diterima setiap subscriber baru sampai ditimpa.</>, <>Publish with <b>Retain</b> to <code>{pubTopic}</code>? The broker stores the message and sends it to every new subscriber until it is overwritten.</>)}
                </span>
                <button
                  className="btn-danger"
                  onClick={() => {
                    setConfirmPub(false);
                    publish();
                  }}
                >
                  {tr("Ya, publish", "Yes, publish")}
                </button>
                <button className="btn-ghost" onClick={() => setConfirmPub(false)}>
                  {tr("Batal", "Cancel")}
                </button>
              </div>
            )}
          </div>
        </div>

        {probe && (
          <div className="subcard" style={{ marginTop: 12 }}>
            <div className="card-header-row">
              <h3>{tr("Hasil Uji Broker", "Broker Test Result")}</h3>
              <span className={`badge ${probe.accepted ? (probe.anonymous ? "status-warn" : "status-alive") : "status-dead"}`}>
                {probe.accepted ? (probe.anonymous ? tr("Anonim diterima", "Anonymous accepted") : tr("Login diterima", "Login accepted")) : tr("Ditolak / gagal", "Rejected / failed")}
              </span>
            </div>
            <div>{tb(probe.message)}</div>
            {probe.broker_version && <div className="mono-small">{tr("Versi broker", "Broker version")}: {probe.broker_version}</div>}
            {probe.accepted && probe.anonymous && (
              <div className="help-text">
                {tr("Broker menerima koneksi tanpa autentikasi. Pada lingkungan produksi ini sebaiknya dinonaktifkan.", "The broker accepts connections without authentication. This should be disabled in production.")}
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
              {tr("Topik", "Topics")} ({topicCount})
            </button>
            <button className={view === "log" ? "btn-primary" : "btn-ghost"} onClick={() => setView("log")}>
              {tr("Log Pesan", "Message Log")} ({messages.length})
            </button>
          </div>
          <div className="filter-bar">
            <input type="text" placeholder="Filter topic / payload..." value={filter} onChange={(e) => setFilter(e.target.value)} />
            <button className="btn-ghost" onClick={() => setPaused(!paused)}>
              {paused ? tr("Lanjutkan", "Resume") : tr("Jeda", "Pause")}
            </button>
            <button
              className="btn-ghost"
              onClick={async () => {
                setMessages([]);
                setTopics({});
                await invoke("mqtt_clear").catch(() => {});
              }}
            >
              {tr("Bersihkan", "Clear")}
            </button>
          </div>
        </div>
        <MessageView view={view} topics={topics} messages={messages} filter={filter} onPick={setPubTopic} />
      </section>
    </main>
  );
}
