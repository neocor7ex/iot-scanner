import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Prefill, toStr } from "./common";
import { tb, tr } from "./i18n";

interface RestResponse {
  status: number;
  status_text: string;
  duration_ms: number;
  size_bytes: number;
  headers: [string, string][];
  body: string;
  truncated: boolean;
  final_url: string;
  content_type: string;
}

interface ProbeHit {
  path: string;
  status: number;
  content_type: string;
  server: string;
  size_bytes: number;
  note: string;
}

export default function RestPanel({
  toast,
  prefill,
}: {
  toast: (m: string) => void;
  prefill: Prefill | null;
}) {
  const [method, setMethod] = useState("GET");
  const [url, setUrl] = useState("http://127.0.0.1:8099/api/v1/status");
  const [authKind, setAuthKind] = useState("none");
  const [authUser, setAuthUser] = useState("");
  const [authSecret, setAuthSecret] = useState("");
  const [headerKey, setHeaderKey] = useState("Accept");
  const [headerVal, setHeaderVal] = useState("application/json");
  const [body, setBody] = useState('{"sensor": "temp", "value": 25.4}');
  const [timeoutMs] = useState(8000);
  const [insecureTls, setInsecureTls] = useState(true);
  const [followRedirects, setFollowRedirects] = useState(true);

  const [sending, setSending] = useState(false);
  const [resp, setResp] = useState<RestResponse | null>(null);

  const [probeUrl, setProbeUrl] = useState("http://127.0.0.1:8099");
  const [probing, setProbing] = useState(false);
  const [probes, setProbes] = useState<ProbeHit[] | null>(null);

  useEffect(() => {
    if (prefill) {
      const scheme = prefill.port === 443 || prefill.port === 8443 ? "https" : "http";
      const base = `${scheme}://${prefill.host}:${prefill.port}`;
      setUrl(`${base}/`);
      setProbeUrl(base);
    }
  }, [prefill]);

  const sendRequest = async () => {
    setSending(true);
    try {
      const headers: [string, string][] =
        headerKey.trim() && headerVal.trim() ? [[headerKey.trim(), headerVal.trim()]] : [];
      const r = await invoke<RestResponse>("rest_request", {
        params: {
          method,
          url,
          headers,
          auth_kind: authKind,
          auth_user: authUser || null,
          auth_secret: authSecret || null,
          body: ["POST", "PUT", "PATCH"].includes(method) ? body : null,
          timeout_ms: timeoutMs,
          insecure_tls: insecureTls,
          follow_redirects: followRedirects,
        },
      });
      setResp(r);
    } catch (e) {
      toast(toStr(e));
    } finally {
      setSending(false);
    }
  };

  const runProbe = async () => {
    setProbing(true);
    setProbes(null);
    try {
      const hits = await invoke<ProbeHit[]>("rest_probe", {
        baseUrl: probeUrl,
        insecureTls,
      });
      setProbes(hits);
      toast(tr(`Probe REST selesai: ${hits.length} endpoint aktif ditemukan.`, `REST probe finished: ${hits.length} active endpoint(s) found.`));
    } catch (e) {
      toast(toStr(e));
    } finally {
      setProbing(false);
    }
  };

  return (
    <main className="main-content">
      <section className="card">
        <div className="card-header-row">
          <div>
            <h2>REST / HTTP IoT API Scanner & Client</h2>
            <p className="help-text" style={{ marginBottom: 0 }}>
              {tr("Uji REST endpoint perangkat IoT/Gateway (mendukung Basic Auth, Bearer Token, dan Self-Signed TLS).", "Test REST endpoints of IoT devices and gateways (supports Basic Auth, Bearer Token and self-signed TLS).")}
            </p>
          </div>
          <div className="preset-buttons">
            <button
              className="btn-ghost"
              onClick={() => setUrl("http://127.0.0.1:8099/api/v1/status")}
            >
              Local Test (/api/v1/status)
            </button>
            <button className="btn-ghost" onClick={() => setUrl("http://127.0.0.1:8099/health")}>
              Local Health (/health)
            </button>
          </div>
        </div>

        <div className="url-bar">
          <select
            className="method-select"
            value={method}
            onChange={(e) => setMethod(e.target.value)}
          >
            {["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"].map((m) => (
              <option key={m} value={m}>
                {m}
              </option>
            ))}
          </select>
          <input
            type="text"
            className="url-input"
            value={url}
            onChange={(e) => setUrl(e.target.value)}
            placeholder="http://192.168.1.10:8080/api/v1/status"
          />
          <button className="btn-primary btn-run" disabled={sending} onClick={sendRequest}>
            {sending ? tr("Mengirim...", "Sending...") : tr("Kirim Request", "Send Request")}
          </button>
        </div>

        <div className="grid-3">
          <div className="subcard">
            <h3>{tr("Autentikasi API", "API Authentication")}</h3>
            <label className="field-label">{tr("Tipe Auth", "Auth Type")}</label>
            <select value={authKind} onChange={(e) => setAuthKind(e.target.value)}>
              <option value="none">{tr("Tanpa Autentikasi", "No Authentication")}</option>
              <option value="bearer">Bearer Token / API Key</option>
              <option value="basic">HTTP Basic Auth</option>
            </select>
            {authKind === "basic" && (
              <div className="row-2">
                <input
                  type="text"
                  placeholder="Username"
                  value={authUser}
                  onChange={(e) => setAuthUser(e.target.value)}
                />
                <input
                  type="password"
                  placeholder="Password"
                  value={authSecret}
                  onChange={(e) => setAuthSecret(e.target.value)}
                />
              </div>
            )}
            {authKind === "bearer" && (
              <input
                type="password"
                placeholder="Bearer Token"
                value={authSecret}
                onChange={(e) => setAuthSecret(e.target.value)}
              />
            )}
          </div>

          <div className="subcard">
            <h3>{tr("Header & Opsi TLS", "Headers & TLS Options")}</h3>
            <div className="row-2">
              <input
                type="text"
                placeholder="Header Name"
                value={headerKey}
                onChange={(e) => setHeaderKey(e.target.value)}
              />
              <input
                type="text"
                placeholder="Header Value"
                value={headerVal}
                onChange={(e) => setHeaderVal(e.target.value)}
              />
            </div>
            <div className="sim-toggle-row">
              <label className="checkbox-label">
                <input
                  type="checkbox"
                  checked={insecureTls}
                  onChange={(e) => setInsecureTls(e.target.checked)}
                />
                {tr("Izinkan Self-Signed TLS", "Allow Self-Signed TLS")}
              </label>
              <label className="checkbox-label">
                <input
                  type="checkbox"
                  checked={followRedirects}
                  onChange={(e) => setFollowRedirects(e.target.checked)}
                />
                Follow Redirect
              </label>
            </div>
          </div>

          <div className="subcard">
            <h3>{tr("Auto-Discover Endpoint IoT", "Auto-Discover IoT Endpoints")}</h3>
            <div className="url-bar" style={{ marginBottom: 4 }}>
              <input
                type="text"
                className="url-input"
                value={probeUrl}
                onChange={(e) => setProbeUrl(e.target.value)}
                placeholder="http://127.0.0.1:8099"
              />
              <button className="btn-secondary" disabled={probing} onClick={runProbe}>
                {probing ? tr("Memindai...", "Scanning...") : "Scan Path"}
              </button>
            </div>
            <span className="help-text" style={{ marginBottom: 0 }}>
              {tr(<>Memindai 20 path umum IoT (<code>/api</code>, <code>/health</code>,{" "} <code>/metrics</code>, <code>/swagger.json</code>, <code>/devices</code>).</>, <>Scans 20 common IoT paths (<code>/api</code>, <code>/health</code>,{" "}<code>/metrics</code>, <code>/swagger.json</code>, <code>/devices</code>).</>)}
            </span>
          </div>
        </div>

        {["POST", "PUT", "PATCH"].includes(method) && (
          <div style={{ marginTop: 10 }}>
            <label className="field-label">Request Payload (JSON / Text)</label>
            <textarea
              rows={3}
              className="code-textarea"
              value={body}
              onChange={(e) => setBody(e.target.value)}
            />
          </div>
        )}

        {probes && (
          <div className="subcard" style={{ marginTop: 12 }}>
            <h3>{tr(`Hasil Auto-Discover Endpoint (${probes.length} ditemukan)`, `Auto-Discover Results (${probes.length} found)`)}</h3>
            {probes.length === 0 ? (
              <div className="help-text">{tr("Tidak ada endpoint standar yang merespons 2xx/3xx/401.", "No standard endpoint responded with 2xx/3xx/401.")}</div>
            ) : (
              <div className="table-wrapper">
                <table className="ua-table">
                  <thead>
                    <tr>
                      <th>Path</th>
                      <th>Status</th>
                      <th>Content-Type</th>
                      <th>{tr("Ukuran", "Size")}</th>
                      <th>{tr("Keterangan", "Note")}</th>
                      <th></th>
                    </tr>
                  </thead>
                  <tbody>
                    {probes.map((p) => (
                      <tr key={p.path}>
                        <td className="mono-small">{p.path}</td>
                        <td>
                          <span
                            className={`badge ${
                              p.status < 300 ? "status-alive" : "status-warn"
                            }`}
                          >
                            {p.status}
                          </span>
                        </td>
                        <td className="mono-small">{p.content_type || "-"}</td>
                        <td>{p.size_bytes} B</td>
                        <td>{tb(p.note)}</td>
                        <td>
                          <button
                            className="btn-xs btn-primary"
                            onClick={() =>
                              setUrl(`${probeUrl.replace(/\/$/, "")}${p.path}`)
                            }
                          >
                            {tr("Buka", "Open")}
                          </button>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </div>
        )}

        {resp && (
          <div className="results-split" style={{ marginTop: 14 }}>
            <div className="subcard">
              <div className="card-header-row">
                <h3>
                  Response Body{" "}
                  <span
                    className={`badge ${
                      resp.status < 400 ? "status-alive" : "status-dead"
                    }`}
                  >
                    {resp.status} {resp.status_text}
                  </span>
                </h3>
                <span className="mono-small">
                  {resp.duration_ms} ms • {resp.size_bytes} B
                </span>
              </div>
              <pre className="response-pre">{resp.body || tr("(Kosong)", "(Empty)")}</pre>
            </div>
            <div className="subcard">
              <h3>Response Headers ({resp.headers.length})</h3>
              <div className="headers-list" style={{ maxHeight: 260 }}>
                {resp.headers.map(([k, v], i) => (
                  <div key={i} className="header-line">
                    <span className="header-key">{k}:</span>{" "}
                    <span className="header-val">{v}</span>
                  </div>
                ))}
              </div>
            </div>
          </div>
        )}
      </section>
    </main>
  );
}
