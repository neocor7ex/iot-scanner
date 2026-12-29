import { useCallback, useState } from "react";
import "./App.css";
import Logo from "./Logo";
import ThemeToggle from "./ThemeToggle";
import LanguageMenu from "./LanguageMenu";
import OpcPanel from "./OpcPanel";
import MqttPanel from "./MqttPanel";
import ModbusPanel from "./ModbusPanel";
import RestPanel from "./RestPanel";
import CoapPanel from "./CoapPanel";
import DiscoveryPanel from "./DiscoveryPanel";
import { Prefill, TabId } from "./common";
import { tb, tr, useLang } from "./i18n";

function App() {
  useLang(); // gambar ulang semua panel saat bahasa berganti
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
    showToast(tr(`Membuka ${host}:${port} di tab ${tab.toUpperCase()}`, `Opening ${host}:${port} in the ${tab.toUpperCase()} tab`));
  };

  return (
    <div className="app-shell">
      {/* Top Header Bar */}
      <header className="top-header">
        <div className="brand-block">
          <Logo size={44} />
          <h1>IoT Scanner</h1>
        </div>

        <div className="header-tools">
          <ThemeToggle />
          <LanguageMenu />
        </div>
      </header>

      {/* Navigation Tabs */}
      <nav className="nav-tabs">
        <button
          className={`tab-btn ${activeTab === "opc" ? "active" : ""}`}
          aria-current={activeTab === "opc" ? "page" : undefined}
          onClick={() => setActiveTab("opc")}
        >
          1. OPC UA Client
        </button>
        <button
          className={`tab-btn ${activeTab === "mqtt" ? "active" : ""}`}
          aria-current={activeTab === "mqtt" ? "page" : undefined}
          onClick={() => setActiveTab("mqtt")}
        >
          2. MQTT Scanner & Client
        </button>
        <button
          className={`tab-btn ${activeTab === "modbus" ? "active" : ""}`}
          aria-current={activeTab === "modbus" ? "page" : undefined}
          onClick={() => setActiveTab("modbus")}
        >
          3. Modbus TCP
        </button>
        <button
          className={`tab-btn ${activeTab === "rest" ? "active" : ""}`}
          aria-current={activeTab === "rest" ? "page" : undefined}
          onClick={() => setActiveTab("rest")}
        >
          4. REST / HTTP IoT
        </button>
        <button
          className={`tab-btn ${activeTab === "coap" ? "active" : ""}`}
          aria-current={activeTab === "coap" ? "page" : undefined}
          onClick={() => setActiveTab("coap")}
        >
          5. CoAP (UDP)
        </button>
        <button
          className={`tab-btn ${activeTab === "discovery" ? "active" : ""}`}
          aria-current={activeTab === "discovery" ? "page" : undefined}
          onClick={() => setActiveTab("discovery")}
        >
          6. Multi-Protocol Discovery
        </button>
      </nav>

      {toast && <div className="toast-banner" role="status">{tb(toast)}</div>}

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
