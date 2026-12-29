import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { TabId, downloadJson, parsePorts, toStr } from "./common";
import { tb, tr } from "./i18n";

interface ServiceHit {
  host: string;
  port: number;
  service: string;
  detail: string;
  verified: boolean;
}

interface BacnetDevice {
  address: string;
  device_instance: number;
  max_apdu: number;
  segmentation: string;
  vendor_id: number;
}

interface SsdpDevice {
  address: string;
  server: string;
  location: string;
  st: string;
  usn: string;
}

export default function DiscoveryPanel({
  toast,
  onOpenProtocol,
}: {
  toast: (m: string) => void;
  onOpenProtocol: (tab: TabId, host: string, port: number) => void;
}) {
  const [target, setTarget] = useState("127.0.0.1");
  const [portsText, setPortsText] = useState(
    "80,102,443,502,1025,1880,1883,2404,4840,5000,5001,5002,5007,5010,5020,5562,5672,8080,8099,8883,20000,44818"
  );
  const [timeoutMs, setTimeoutMs] = useState(600);
  const [scanning, setScanning] = useState(false);
  const [hits, setHits] = useState<ServiceHit[] | null>(null);

  const [bacTarget, setBacTarget] = useState("255.255.255.255");
  const [bacPort, setBacPort] = useState(47808);
  const [bacBusy, setBacBusy] = useState(false);
  const [bacDevs, setBacDevs] = useState<BacnetDevice[] | null>(null);

  const [ssdpBusy, setSsdpBusy] = useState(false);
  const [ssdpDevs, setSsdpDevs] = useState<SsdpDevice[] | null>(null);

  const runTcpScan = async () => {
    setScanning(true);
    setHits(null);
    try {
      const res = await invoke<ServiceHit[]>("iot_scan", {
        target,
        ports: parsePorts(portsText),
        connectTimeoutMs: timeoutMs,
      });
      setHits(res);
      toast(tr(`Pemindaian selesai: ${res.length} layanan IoT ditemukan.`, `Scan finished: ${res.length} IoT service(s) found.`));
    } catch (e) {
      toast(toStr(e));
    } finally {
      setScanning(false);
    }
  };

  const runBacnet = async () => {
    setBacBusy(true);
    setBacDevs(null);
    try {
      const res = await invoke<BacnetDevice[]>("bacnet_whois", {
        target: bacTarget,
        port: bacPort,
        timeoutMs: 2500,
      });
      setBacDevs(res);
      toast(tr(`BACnet Who-Is selesai: ${res.length} perangkat I-Am.`, `BACnet Who-Is finished: ${res.length} I-Am device(s).`));
    } catch (e) {
      toast(toStr(e));
    } finally {
      setBacBusy(false);
    }
  };

  const runSsdp = async () => {
    setSsdpBusy(true);
    setSsdpDevs(null);
    try {
      const res = await invoke<SsdpDevice[]>("ssdp_discover", { timeoutMs: 2500 });
      setSsdpDevs(res);
      toast(tr(`SSDP M-SEARCH selesai: ${res.length} perangkat UPnP/IoT merespons.`, `SSDP M-SEARCH finished: ${res.length} UPnP/IoT device(s) responded.`));
    } catch (e) {
      toast(toStr(e));
    } finally {
      setSsdpBusy(false);
    }
  };

  const mapTab = (h: ServiceHit): { tab: TabId; label: string } | null => {
    if (h.port === 4840 || h.port === 4841 || h.service.includes("OPC UA")) {
      return { tab: "opc", label: tr("Buka di OPC UA", "Open in OPC UA") };
    }
    if (h.port === 1883 || h.port === 8883 || h.service.includes("MQTT")) {
      return { tab: "mqtt", label: tr("Buka di MQTT", "Open in MQTT") };
    }
    if (h.port === 502 || h.port === 5020 || h.service.includes("Modbus")) {
      return { tab: "modbus", label: tr("Buka di Modbus", "Open in Modbus") };
    }
    if ([80, 443, 1880, 8080, 8099, 8443].includes(h.port) || h.service.includes("HTTP")) {
      return { tab: "rest", label: tr("Buka di REST", "Open in REST") };
    }
    return null;
  };

  return (
    <main className="main-content">
      <section className="card">
        <div className="card-header-row">
          <div>
            <h2>Multi-Protocol IoT Network Scanner</h2>
            <p className="help-text" style={{ marginBottom: 0 }}>
              {tr(<>Memindai port protokol industri & IoT (OPC UA, MQTT, Modbus, Mitsubishi MC Protocol/SLMP, S7comm, EtherNet/IP, DNP3, IEC-104, AMQP, HTTP/REST) disertai verifikasi fingerprint aktif.</>, <>Scans industrial and IoT protocol ports (OPC UA, MQTT, Modbus, Mitsubishi MC Protocol/SLMP, S7comm, EtherNet/IP, DNP3, IEC-104, AMQP, HTTP/REST) and verifies them with active fingerprinting.</>)}
            </p>
          </div>
          <button
            className="btn-ghost"
            disabled={!hits?.length}
            onClick={() => downloadJson("iot-discovery.json", hits)}
          >
            Export JSON
          </button>
        </div>

        <div className="url-bar">
          <input
            type="text"
            style={{ width: 240 }}
            value={target}
            onChange={(e) => setTarget(e.target.value)}
            placeholder={tr("127.0.0.1 atau 192.168.1.0/24", "127.0.0.1 or 192.168.1.0/24")}
          />
          <input
            type="text"
            className="url-input"
            value={portsText}
            onChange={(e) => setPortsText(e.target.value)}
          />
          <input
            type="number"
            style={{ width: 100 }}
            value={timeoutMs}
            min={200}
            step={100}
            onChange={(e) => setTimeoutMs(Number(e.target.value))}
            title="Timeout (ms)"
          />
          <button className="btn-primary btn-run" disabled={scanning} onClick={runTcpScan}>
            {scanning ? tr("Memindai...", "Scanning...") : tr("Scan Layanan IoT", "Scan IoT Services")}
          </button>
        </div>

        {hits && hits.length === 0 && (
          <div className="empty-state">{tr("Tidak ditemukan port layanan IoT yang terbuka.", "No open IoT service ports found.")}</div>
        )}
        {hits && hits.length > 0 && (
          <div className="table-wrapper">
            <table className="ua-table">
              <thead>
                <tr>
                  <th>Host</th>
                  <th>Port</th>
                  <th>{tr("Protokol / Layanan", "Protocol / Service")}</th>
                  <th>{tr("Verifikasi", "Verification")}</th>
                  <th>{tr("Detail Fingerprint", "Fingerprint Details")}</th>
                  <th>{tr("Aksi", "Action")}</th>
                </tr>
              </thead>
              <tbody>
                {hits.map((h) => {
                  const action = mapTab(h);
                  return (
                    <tr key={`${h.host}:${h.port}:${h.detail}`}>
                      <td className="mono-small">{h.host}</td>
                      <td className="mono-small">{h.port}</td>
                      <td>
                        <strong>{h.service}</strong>
                      </td>
                      <td>
                        <span className={`badge ${h.verified ? "status-alive" : "status-warn"}`}>
                          {h.verified ? "VERIFIED" : "PORT OPEN"}
                        </span>
                      </td>
                      <td className="mono-small">{tb(h.detail)}</td>
                      <td>
                        {action && (
                          <button
                            className="btn-xs btn-primary"
                            onClick={() => onOpenProtocol(action.tab, h.host, h.port)}
                          >
                            {action.label}
                          </button>
                        )}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </section>

      <div className="results-split">
        <section className="card">
          <div className="card-header-row">
            <div>
              <h3>BACnet/IP Discovery (UDP Who-Is / I-Am)</h3>
              <p className="help-text" style={{ marginBottom: 0 }}>
                {tr("Standar gedung pintar & HVAC (port UDP 47808).", "Smart building & HVAC standard (UDP port 47808).")}
              </p>
            </div>
          </div>
          <div className="url-bar">
            <input
              type="text"
              className="url-input"
              value={bacTarget}
              onChange={(e) => setBacTarget(e.target.value)}
              placeholder={tr("192.168.1.255 atau IP perangkat", "192.168.1.255 or a device IP")}
            />
            <input
              type="number"
              style={{ width: 100 }}
              value={bacPort}
              onChange={(e) => setBacPort(Number(e.target.value))}
            />
            <button className="btn-secondary" disabled={bacBusy} onClick={runBacnet}>
              {bacBusy ? tr("Menunggu I-Am...", "Waiting for I-Am...") : tr("Kirim Who-Is", "Send Who-Is")}
            </button>
          </div>
          {bacDevs &&
            (bacDevs.length === 0 ? (
              <div className="empty-state">{tr("Tidak ada balasan BACnet I-Am.", "No BACnet I-Am replies.")}</div>
            ) : (
              <div className="table-wrapper">
                <table className="ua-table">
                  <thead>
                    <tr>
                      <th>{tr("Alamat", "Address")}</th>
                      <th>Device ID</th>
                      <th>Vendor ID</th>
                      <th>Max APDU</th>
                    </tr>
                  </thead>
                  <tbody>
                    {bacDevs.map((d) => (
                      <tr key={`${d.address}-${d.device_instance}`}>
                        <td className="mono-small">{d.address}</td>
                        <td>
                          <strong>#{d.device_instance}</strong>
                        </td>
                        <td>{d.vendor_id}</td>
                        <td>{d.max_apdu}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            ))}
        </section>

        <section className="card">
          <div className="card-header-row">
            <div>
              <h3>SSDP / UPnP LAN Discovery (UDP 1900)</h3>
              <p className="help-text" style={{ marginBottom: 0 }}>
                {tr("Menemukan gateway IoT, IP camera, dan router pintar di jaringan lokal.", "Finds IoT gateways, IP cameras and smart routers on the local network.")}
              </p>
            </div>
            <button className="btn-secondary" disabled={ssdpBusy} onClick={runSsdp}>
              {ssdpBusy ? tr("Mencari...", "Searching...") : tr("Mulai SSDP M-SEARCH", "Start SSDP M-SEARCH")}
            </button>
          </div>
          {ssdpDevs &&
            (ssdpDevs.length === 0 ? (
              <div className="empty-state">{tr("Tidak ada perangkat UPnP/SSDP yang merespons.", "No UPnP/SSDP devices responded.")}</div>
            ) : (
              <div className="table-wrapper" style={{ maxHeight: 260, overflowY: "auto" }}>
                <table className="ua-table">
                  <thead>
                    <tr>
                      <th>IP</th>
                      <th>Server</th>
                      <th>Target (ST)</th>
                      <th>Location</th>
                    </tr>
                  </thead>
                  <tbody>
                    {ssdpDevs.map((d, i) => (
                      <tr key={i}>
                        <td className="mono-small">{d.address}</td>
                        <td className="mono-small">{d.server || "-"}</td>
                        <td className="mono-small">{d.st}</td>
                        <td className="mono-small">{d.location}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            ))}
        </section>
      </div>
    </main>
  );
}
