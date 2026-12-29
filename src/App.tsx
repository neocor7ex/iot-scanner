import { useCallback, useState } from "react";
import "./App.css";
import Logo from "./Logo";
import OpcPanel from "./OpcPanel";
import MqttPanel from "./MqttPanel";
import ModbusPanel from "./ModbusPanel";
import RestPanel from "./RestPanel";
import CoapPanel from "./CoapPanel";
import DiscoveryPanel from "./DiscoveryPanel";
import { Prefill, TabId } from "./common";

function App() {
  const [activeTab, setActiveTab] = useState<TabId>("opc");
  const [toast, setToast] = useState<string | null>(null);
  const [prefills, setPrefills] = useState<Partial<Record<TabId, Prefill>>>({});

  // Identitas harus stabil: panel memakainya sebagai dependency efek polling.
  const showToast = useCallback((msg: string) => {
    setToast(msg);
    setTimeout(() => {
      setToast((prev) => (prev === msg ? null : prev));
    }, 3500);
  }, []);

  const handleOpenProtocol = (tab: TabId, host: string, port: number) => {
    setPrefills((prev) => ({
      ...prev,
      [tab]: { host, port, nonce: Date.now() },
    }));
    setActiveTab(tab);
    showToast(`Membuka ${host}:${port} di tab ${tab.toUpperCase()}`);
  };

  return (
    <div className="app-shell">
      {/* Top Header Bar */}
      <header className="top-header">
        <div className="brand-block">
          <Logo size={44} />
          <h1>IoT Scanner</h1>
        </div>

        <div className="status-pills">
          <div className="status-pill" onClick={() => setActiveTab("opc")}>
            <span className="pill-label">OPC UA</span>
            <span className="pill-value">opc.tcp (4840)</span>
          </div>
          <div className="status-pill" onClick={() => setActiveTab("mqtt")}>
            <span className="pill-label">MQTT Broker</span>
            <span className="pill-value">TCP/TLS (1883/8883)</span>
          </div>
          <div className="status-pill" onClick={() => setActiveTab("modbus")}>
            <span className="pill-label">Modbus TCP</span>
            <span className="pill-value">FC 01–04 & 43 (502)</span>
          </div>
          <div className="status-pill" onClick={() => setActiveTab("coap")}>
            <span className="pill-label">CoAP</span>
            <span className="pill-value">UDP RFC 7252 (5683)</span>
          </div>
          <div className="status-pill" onClick={() => setActiveTab("discovery")}>
            <span className="pill-label">Multi-Scanner</span>
            <span className="pill-value sim-on">BACnet • SSDP • S7 • DNP3</span>
          </div>
        </div>
      </header>

      {/* Navigation Tabs */}
      <nav className="nav-tabs">
        <button
          className={`tab-btn ${activeTab === "opc" ? "active" : ""}`}
          onClick={() => setActiveTab("opc")}
        >
          1. OPC UA Client
        </button>
        <button
          className={`tab-btn ${activeTab === "mqtt" ? "active" : ""}`}
          onClick={() => setActiveTab("mqtt")}
        >
          2. MQTT Scanner & Client
        </button>
        <button
          className={`tab-btn ${activeTab === "modbus" ? "active" : ""}`}
          onClick={() => setActiveTab("modbus")}
        >
          3. Modbus TCP
        </button>
        <button
          className={`tab-btn ${activeTab === "rest" ? "active" : ""}`}
          onClick={() => setActiveTab("rest")}
        >
          4. REST / HTTP IoT
        </button>
        <button
          className={`tab-btn ${activeTab === "coap" ? "active" : ""}`}
          onClick={() => setActiveTab("coap")}
        >
          5. CoAP (UDP)
        </button>
        <button
          className={`tab-btn ${activeTab === "discovery" ? "active" : ""}`}
          onClick={() => setActiveTab("discovery")}
        >
          6. Multi-Protocol Discovery
        </button>
      </nav>

      {toast && <div className="toast-banner">{toast}</div>}

      {activeTab === "opc" && <OpcPanel toast={showToast} prefill={prefills.opc ?? null} />}
      {activeTab === "mqtt" && <MqttPanel toast={showToast} prefill={prefills.mqtt ?? null} />}
      {activeTab === "modbus" && <ModbusPanel toast={showToast} prefill={prefills.modbus ?? null} />}
      {activeTab === "rest" && <RestPanel toast={showToast} prefill={prefills.rest ?? null} />}
      {activeTab === "coap" && <CoapPanel toast={showToast} prefill={prefills.coap ?? null} />}
      {activeTab === "discovery" && (
        <DiscoveryPanel toast={showToast} onOpenProtocol={handleOpenProtocol} />
      )}
    </div>
  );
}

export default App;
