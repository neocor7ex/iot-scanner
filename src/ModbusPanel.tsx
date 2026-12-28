import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Prefill, downloadJson, parsePorts, toStr } from "./common";

interface ModbusReadResult {
  function: number;
  address: number;
  count: number;
  registers: number[];
  bits: boolean[];
  duration_ms: number;
  request_hex: string;
  response_hex: string;
}

interface ModbusUnit {
  unit_id: number;
  status: string;
  device_id: [string, string][];
}

interface ModbusScanHit {
  host: string;
  port: number;
  units: ModbusUnit[];
}

export default function ModbusPanel({
  toast,
  prefill,
}: {
  toast: (m: string) => void;
  prefill: Prefill | null;
}) {
  const [sub, setSub] = useState<"reader" | "scanner">("reader");

  const [host, setHost] = useState("127.0.0.1");
  const [port, setPort] = useState(5020);
  const [unitId, setUnitId] = useState(1);
  const [fnCode, setFnCode] = useState(3);
  const [address, setAddress] = useState(0);
  const [count, setCount] = useState(10);
  const [timeoutMs, setTimeoutMs] = useState(1500);
  const [reading, setReading] = useState(false);
  const [polling, setPolling] = useState(false);
  const [result, setResult] = useState<ModbusReadResult | null>(null);

  const [scanTarget, setScanTarget] = useState("127.0.0.1");
  const [scanPorts, setScanPorts] = useState("502,5020");
  const [unitStart, setUnitStart] = useState(1);
  const [unitEnd, setUnitEnd] = useState(5);
  const [scanning, setScanning] = useState(false);
  const [hits, setHits] = useState<ModbusScanHit[] | null>(null);

  useEffect(() => {
    if (prefill) {
      setHost(prefill.host);
      setPort(prefill.port);
      setSub("reader");
    }
  }, [prefill]);

  const readNow = async () => {
    setReading(true);
    try {
      const res = await invoke<ModbusReadResult>("modbus_read", {
        params: {
          host,
          port,
          unit_id: unitId,
          function: fnCode,
          address,
          count,
          timeout_ms: timeoutMs,
        },
      });
      setResult(res);
    } catch (e) {
      toast(toStr(e));
      setPolling(false);
    } finally {
      setReading(false);
    }
  };

  useEffect(() => {
    if (!polling) return;
    const t = setInterval(() => {
      readNow();
    }, 1000);
    return () => clearInterval(t);
  }, [polling, host, port, unitId, fnCode, address, count, timeoutMs]);

  const runScan = async () => {
    setScanning(true);
    setHits(null);
    try {
      const ports = parsePorts(scanPorts);
      const res = await invoke<ModbusScanHit[]>("modbus_scan", {
        target: scanTarget,
        ports,
        unitStart,
        unitEnd,
        timeoutMs: 800,
      });
      setHits(res);
      toast(`Scan Modbus selesai: ${res.length} endpoint terbuka.`);
    } catch (e) {
      toast(toStr(e));
    } finally {
      setScanning(false);
    }
  };

  const toSigned16 = (v: number) => (v >= 0x8000 ? v - 0x10000 : v);

  return (
    <main className="main-content">
      <section className="card">
        <div className="card-header-row">
          <div>
            <h2>Modbus TCP Explorer & Unit Scanner</h2>
            <p className="help-text" style={{ marginBottom: 0 }}>
              Mendukung Function Code 01–04 (Read-Only) serta identifikasi perangkat FC 43 / MEI 0x0E.
            </p>
          </div>
          <div className="preset-buttons">
            <button
              className={sub === "reader" ? "btn-primary" : "btn-ghost"}
              onClick={() => setSub("reader")}
            >
              Register & Coil Reader
            </button>
            <button
              className={sub === "scanner" ? "btn-primary" : "btn-ghost"}
              onClick={() => setSub("scanner")}
            >
              Modbus Network & Unit Scanner
            </button>
          </div>
        </div>

        {sub === "reader" && (
          <>
            <div className="grid-3">
              <div className="subcard">
                <h3>Target Modbus TCP</h3>
                <div className="row-2">
                  <div>
                    <label className="field-label">Host / IP PLC</label>
                    <input
                      type="text"
                      value={host}
                      onChange={(e) => setHost(e.target.value)}
                      placeholder="127.0.0.1"
                    />
                  </div>
                  <div>
                    <label className="field-label">Port (Default 502)</label>
                    <input
                      type="number"
                      value={port}
                      onChange={(e) => setPort(Number(e.target.value))}
                    />
                  </div>
                </div>
                <div className="row-2">
                  <div>
                    <label className="field-label">Unit ID / Slave ID</label>
                    <input
                      type="number"
                      min={0}
                      max={255}
                      value={unitId}
                      onChange={(e) => setUnitId(Number(e.target.value))}
                    />
                  </div>
                  <div>
                    <label className="field-label">Timeout (ms)</label>
                    <input
                      type="number"
                      min={200}
                      step={100}
                      value={timeoutMs}
                      onChange={(e) => setTimeoutMs(Number(e.target.value))}
                    />
                  </div>
                </div>
              </div>

              <div className="subcard">
                <h3>Function & Rentang Alamat</h3>
                <label className="field-label">Function Code</label>
                <select value={fnCode} onChange={(e) => setFnCode(Number(e.target.value))}>
                  <option value={3}>FC 03 - Read Holding Registers (4x)</option>
                  <option value={4}>FC 04 - Read Input Registers (3x)</option>
                  <option value={1}>FC 01 - Read Coils (0x)</option>
                  <option value={2}>FC 02 - Read Discrete Inputs (1x)</option>
                </select>
                <div className="row-2">
                  <div>
                    <label className="field-label">Start Address (0-based)</label>
                    <input
                      type="number"
                      min={0}
                      max={65535}
                      value={address}
                      onChange={(e) => setAddress(Number(e.target.value))}
                    />
                  </div>
                  <div>
                    <label className="field-label">Jumlah (Quantity)</label>
                    <input
                      type="number"
                      min={1}
                      max={125}
                      value={count}
                      onChange={(e) => setCount(Number(e.target.value))}
                    />
                  </div>
                </div>
              </div>

              <div className="subcard">
                <h3>Eksekusi & Frame ADU</h3>
                <div className="preset-buttons">
                  <button className="btn-primary" disabled={reading} onClick={readNow}>
                    {reading ? "Membaca..." : "Baca Sekarang"}
                  </button>
                  <button
                    className={polling ? "btn-danger" : "btn-secondary"}
                    onClick={() => setPolling(!polling)}
                  >
                    {polling ? "Stop Polling (1s)" : "Auto-Poll (1s)"}
                  </button>
                </div>
                {result && (
                  <div style={{ marginTop: 6 }}>
                    <div className="mono-small">
                      Waktu respons: <strong>{result.duration_ms} ms</strong>
                    </div>
                    <div className="mono-small">TX: {result.request_hex}</div>
                    <div className="mono-small">RX: {result.response_hex}</div>
                  </div>
                )}
              </div>
            </div>

            {result && (
              <div style={{ marginTop: 14 }}>
                {result.registers.length > 0 ? (
                  <div className="table-wrapper">
                    <table className="ua-table">
                      <thead>
                        <tr>
                          <th>Address</th>
                          <th>UInt16 (Unsigned)</th>
                          <th>Int16 (Signed)</th>
                          <th>Hex</th>
                          <th>Binary (16-bit)</th>
                        </tr>
                      </thead>
                      <tbody>
                        {result.registers.map((val, idx) => (
                          <tr key={idx}>
                            <td className="mono-small">{result.address + idx}</td>
                            <td>
                              <strong>{val}</strong>
                            </td>
                            <td>{toSigned16(val)}</td>
                            <td className="mono-small">
                              0x{val.toString(16).toUpperCase().padStart(4, "0")}
                            </td>
                            <td className="mono-small">
                              {val.toString(2).padStart(16, "0").replace(/(.{4})/g, "$1 ")}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                ) : (
                  <div className="table-wrapper">
                    <table className="ua-table">
                      <thead>
                        <tr>
                          <th>Address</th>
                          <th>Status Bit</th>
                          <th>Nilai</th>
                        </tr>
                      </thead>
                      <tbody>
                        {result.bits.map((b, idx) => (
                          <tr key={idx}>
                            <td className="mono-small">{result.address + idx}</td>
                            <td>
                              <span className={`badge ${b ? "status-alive" : "status-dead"}`}>
                                {b ? "ON (1)" : "OFF (0)"}
                              </span>
                            </td>
                            <td className="mono-small">{b ? 1 : 0}</td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                )}
              </div>
            )}
          </>
        )}

        {sub === "scanner" && (
          <>
            <p className="help-text">
              Memindai port Modbus TCP (default <code>502,5020</code>) dan menguji rentang Unit ID
              menggunakan FC 03 serta membaca identifikasi perangkat (FC 43 / MEI 0x0E).
            </p>
            <div className="url-bar">
              <input
                type="text"
                className="url-input"
                value={scanTarget}
                onChange={(e) => setScanTarget(e.target.value)}
                placeholder="127.0.0.1 atau 192.168.1.1-50"
              />
              <input
                type="text"
                style={{ width: 140 }}
                value={scanPorts}
                onChange={(e) => setScanPorts(e.target.value)}
                placeholder="502,5020"
              />
              <input
                type="number"
                style={{ width: 90 }}
                min={0}
                max={247}
                value={unitStart}
                onChange={(e) => setUnitStart(Number(e.target.value))}
                title="Unit ID Awal"
              />
              <input
                type="number"
                style={{ width: 90 }}
                min={0}
                max={247}
                value={unitEnd}
                onChange={(e) => setUnitEnd(Number(e.target.value))}
                title="Unit ID Akhir"
              />
              <button className="btn-primary" disabled={scanning} onClick={runScan}>
                {scanning ? "Memindai..." : "Mulai Scan"}
              </button>
              <button
                className="btn-ghost"
                disabled={!hits?.length}
                onClick={() => downloadJson("modbus-scan.json", hits)}
              >
                Export JSON
              </button>
            </div>

            {hits && hits.length === 0 && (
              <div className="empty-state">Tidak ditemukan perangkat Modbus TCP yang terbuka.</div>
            )}
            {hits?.map((h) => (
              <div key={`${h.host}:${h.port}`} className="subcard" style={{ marginBottom: 10 }}>
                <div className="card-header-row">
                  <strong className="mono-small">
                    modbus://{h.host}:{h.port}
                  </strong>
                  <button
                    className="btn-xs btn-primary"
                    onClick={() => {
                      setHost(h.host);
                      setPort(h.port);
                      if (h.units.length > 0) setUnitId(h.units[0].unit_id);
                      setSub("reader");
                    }}
                  >
                    Buka di Reader
                  </button>
                </div>
                {h.units.length === 0 ? (
                  <div className="help-text">
                    Port TCP terbuka, namun tidak ada Unit ID pada rentang {unitStart}..{unitEnd} yang merespons.
                  </div>
                ) : (
                  h.units.map((u) => (
                    <div key={u.unit_id} className="mono-small">
                      • <strong>Unit ID {u.unit_id}</strong>: {u.status}
                      {u.device_id.length > 0 &&
                        ` — [${u.device_id.map(([k, v]) => `${k}: ${v}`).join(", ")}]`}
                    </div>
                  ))
                )}
              </div>
            ))}
          </>
        )}
      </section>
    </main>
  );
}
