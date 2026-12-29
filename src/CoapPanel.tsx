import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Prefill, toStr } from "./common";
import { tr } from "./i18n";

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
      toast(tr(`Ditemukan ${res.length} resource CoAP di /.well-known/core`, `Found ${res.length} CoAP resource(s) in /.well-known/core`));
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
      toast(tr(`CoAP multicast selesai: ${res.length} perangkat merespons.`, `CoAP multicast finished: ${res.length} device(s) responded.`));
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
              {tr(<>Protokol ringan berbasis UDP untuk sensor IoT constrained, lengkap dengan{" "} <code>/.well-known/core</code> dan multicast discovery.</>, <>A lightweight UDP protocol for constrained IoT sensors, with <code>/.well-known/core</code> and multicast discovery.</>)}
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
            {tr("Kirim CoAP", "Send CoAP")}
          </button>
        </div>

        {["POST", "PUT"].includes(method) && (
          <div style={{ marginBottom: 12 }}>
            <label className="field-label">{tr("Payload CoAP", "CoAP Payload")}</label>
            <input
              type="text"
              value={payload}
              onChange={(e) => setPayload(e.target.value)}
              placeholder={tr("Contoh: on / off / JSON", "Example: on / off / JSON")}
            />
          </div>
        )}

        <div className="results-split">
          <div className="subcard">
            <h3>{tr("Daftar Resource CoAP (/.well-known/core)", "CoAP Resources (/.well-known/core)")}</h3>
            {!resources ? (
              <div className="empty-state">
                {tr(<>Klik <b>Discover /.well-known/core</b> untuk memuat daftar sensor/aktuator CoAP.</>, <>Click <b>Discover /.well-known/core</b> to load the list of CoAP sensors and actuators.</>)}
              </div>
            ) : resources.length === 0 ? (
              <div className="empty-state">{tr("Tidak ada resource dikembalikan.", "No resources returned.")}</div>
            ) : (
              <div className="table-wrapper">
                <table className="ua-table">
                  <thead>
                    <tr>
                      <th>URI Path</th>
                      <th>{tr("Atribut (RFC 6690)", "Attributes (RFC 6690)")}</th>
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
              <h3>{tr("Respons CoAP", "CoAP Response")}</h3>
              {resp && (
                <span className={`badge ${resp.success ? "status-alive" : "status-warn"}`}>
                  {resp.code} ({resp.duration_ms} ms)
                </span>
              )}
            </div>
            {!resp ? (
              <div className="empty-state">{tr("Belum ada request CoAP dikirim.", "No CoAP request sent yet.")}</div>
            ) : (
              <>
                <div className="mono-small" style={{ marginBottom: 6 }}>
                  Format: {resp.content_format || "raw"} • {resp.size_bytes} bytes
                </div>
                <pre className="response-pre">{resp.payload || tr("(Payload kosong)", "(Empty payload)")}</pre>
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
            <h3>{tr("Hasil Multicast Discovery", "Multicast Discovery Results")} ({nodes.length} node)</h3>
            {nodes.map((n) => (
              <div key={n.address} className="mono-small">
                • <strong>{n.address}</strong>:{" "}
                {n.resources.map((r) => r.path).join(", ") || tr("(tanpa daftar resource)", "(no resource list)")}
              </div>
            ))}
          </div>
        )}
      </section>
    </main>
  );
}
