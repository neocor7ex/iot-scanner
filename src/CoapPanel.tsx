import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Prefill, toStr } from "./common";

interface CoapResponse {
  code: string;
  success: boolean;
  content_format: string;
  payload: string;
  payload_hex: string;
  size_bytes: number;
  duration_ms: number;
}

interface CoapResource {
  path: string;
  attrs: [string, string][];
}

interface CoapNode {
  address: string;
  resources: CoapResource[];
}

export default function CoapPanel({
  toast,
  prefill,
}: {
  toast: (m: string) => void;
  prefill: Prefill | null;
}) {
  const [host, setHost] = useState("127.0.0.1");
  const [port, setPort] = useState(5683);
  const [method, setMethod] = useState("GET");
  const [path, setPath] = useState("/sensors/temp");
  const [query, setQuery] = useState("");
  const [payload, setPayload] = useState("");
  const [timeoutMs] = useState(2000);

  const [busy, setBusy] = useState(false);
  const [resp, setResp] = useState<CoapResponse | null>(null);
  const [resources, setResources] = useState<CoapResource[] | null>(null);
  const [nodes, setNodes] = useState<CoapNode[] | null>(null);

  useEffect(() => {
    if (prefill) {
      setHost(prefill.host);
      setPort(prefill.port || 5683);
    }
  }, [prefill]);

  const send = async (overridePath?: string, overrideMethod?: string) => {
    setBusy(true);
    try {
      const r = await invoke<CoapResponse>("coap_request", {
        params: {
          host,
          port,
          method: overrideMethod ?? method,
          path: overridePath ?? path,
          query,
          payload: ["POST", "PUT"].includes(overrideMethod ?? method) ? payload : "",
          timeout_ms: timeoutMs,
        },
      });
      setResp(r);
    } catch (e) {
      toast(toStr(e));
    } finally {
      setBusy(false);
    }
  };

  const discover = async () => {
    setBusy(true);
    try {
      const res = await invoke<CoapResource[]>("coap_discover", {
        host,
        port,
        timeoutMs,
      });
      setResources(res);
      toast(`Ditemukan ${res.length} resource CoAP di /.well-known/core`);
    } catch (e) {
      toast(toStr(e));
    } finally {
      setBusy(false);
    }
  };

  const multicast = async () => {
    setBusy(true);
    try {
      const res = await invoke<CoapNode[]>("coap_multicast", { timeoutMs: 2500 });
      setNodes(res);
      toast(`CoAP multicast selesai: ${res.length} perangkat merespons.`);
    } catch (e) {
      toast(toStr(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <main className="main-content">
      <section className="card">
        <div className="card-header-row">
          <div>
            <h2>CoAP Client & Resource Discovery (RFC 7252 / UDP 5683)</h2>
            <p className="help-text" style={{ marginBottom: 0 }}>
              Protokol ringan berbasis UDP untuk sensor IoT constrained, lengkap dengan{" "}
              <code>/.well-known/core</code> dan multicast discovery.
            </p>
          </div>
          <div className="preset-buttons">
            <button className="btn-secondary" disabled={busy} onClick={discover}>
              Discover /.well-known/core
            </button>
            <button className="btn-ghost" disabled={busy} onClick={multicast}>
              Multicast Scan (224.0.1.187)
            </button>
          </div>
        </div>

        <div className="url-bar">
          <select
            className="method-select"
            value={method}
            onChange={(e) => setMethod(e.target.value)}
          >
            {["GET", "POST", "PUT", "DELETE"].map((m) => (
              <option key={m} value={m}>
                {m}
              </option>
            ))}
          </select>
          <input
            type="text"
            style={{ width: 170 }}
            value={host}
            onChange={(e) => setHost(e.target.value)}
            placeholder="Host (127.0.0.1)"
          />
          <input
            type="number"
            style={{ width: 100 }}
            value={port}
            onChange={(e) => setPort(Number(e.target.value))}
            placeholder="5683"
          />
          <input
            type="text"
            className="url-input"
            value={path}
            onChange={(e) => setPath(e.target.value)}
            placeholder="/sensors/temp"
          />
          <input
            type="text"
            style={{ width: 140 }}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="query (k=v)"
          />
          <button className="btn-primary" disabled={busy} onClick={() => send()}>
            Kirim CoAP
          </button>
        </div>

        {["POST", "PUT"].includes(method) && (
          <div style={{ marginBottom: 12 }}>
            <label className="field-label">Payload CoAP</label>
            <input
              type="text"
              value={payload}
              onChange={(e) => setPayload(e.target.value)}
              placeholder="Contoh: on / off / JSON"
            />
          </div>
        )}

        <div className="results-split">
          <div className="subcard">
            <h3>Daftar Resource CoAP (/.well-known/core)</h3>
            {!resources ? (
              <div className="empty-state">
                Klik <b>Discover /.well-known/core</b> untuk memuat daftar sensor/aktuator CoAP.
              </div>
            ) : resources.length === 0 ? (
              <div className="empty-state">Tidak ada resource dikembalikan.</div>
            ) : (
              <div className="table-wrapper">
                <table className="ua-table">
                  <thead>
                    <tr>
                      <th>URI Path</th>
                      <th>Atribut (RFC 6690)</th>
                      <th></th>
                    </tr>
                  </thead>
                  <tbody>
                    {resources.map((r) => (
                      <tr key={r.path}>
                        <td className="mono-small">{r.path}</td>
                        <td className="mono-small">
                          {r.attrs.map(([k, v]) => (v ? `${k}=${v}` : k)).join("; ") || "-"}
                        </td>
                        <td>
                          <button
                            className="btn-xs btn-primary"
                            onClick={() => {
                              setPath(r.path);
                              setMethod("GET");
                              send(r.path, "GET");
                            }}
                          >
                            GET
                          </button>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </div>

          <div className="subcard">
            <div className="card-header-row">
              <h3>Respons CoAP</h3>
              {resp && (
                <span className={`badge ${resp.success ? "status-alive" : "status-warn"}`}>
                  {resp.code} ({resp.duration_ms} ms)
                </span>
              )}
            </div>
            {!resp ? (
              <div className="empty-state">Belum ada request CoAP dikirim.</div>
            ) : (
              <>
                <div className="mono-small" style={{ marginBottom: 6 }}>
                  Format: {resp.content_format || "raw"} • {resp.size_bytes} bytes
                </div>
                <pre className="response-pre">{resp.payload || "(Payload kosong)"}</pre>
                {resp.payload_hex && (
                  <div className="mono-small" style={{ marginTop: 6 }}>
                    HEX: {resp.payload_hex}
                  </div>
                )}
              </>
            )}
          </div>
        </div>

        {nodes && (
          <div className="subcard" style={{ marginTop: 12 }}>
            <h3>Hasil Multicast Discovery ({nodes.length} node)</h3>
            {nodes.map((n) => (
              <div key={n.address} className="mono-small">
                • <strong>{n.address}</strong>:{" "}
                {n.resources.map((r) => r.path).join(", ") || "(tanpa daftar resource)"}
              </div>
            ))}
          </div>
        )}
      </section>
    </main>
  );
}
