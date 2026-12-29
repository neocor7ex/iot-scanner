# IoT Scanner

[![CI](https://github.com/neocor7ex/iot-scanner/actions/workflows/ci.yml/badge.svg)](https://github.com/neocor7ex/iot-scanner/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

**English** | [Bahasa Indonesia](README.id.md)

One desktop app to find, identify and talk to industrial and IoT devices. It replaces a pile of single-protocol tools when commissioning, troubleshooting or auditing an OT network.

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/discovery-light.png">
  <img src="docs/discovery-dark.png" alt="Network scan results">
</picture>

<sub>Screenshots use sample data and documentation-only IP addresses. They show the Indonesian interface; English is one click away in the header.</sub>

## What it does

| Protocol | Capabilities |
|---|---|
| **OPC UA** | Endpoint discovery, browse, read, live monitoring via subscriptions, write with confirmation, Sign / SignAndEncrypt |
| **MQTT 3.1.1** | Connect (TCP/TLS), subscribe, publish, live topic view, broker check for anonymous access |
| **Modbus TCP** | Read coils, inputs and registers (FC 01–04), device identification (FC 43), unit ID scan. Read-only by design |
| **REST / HTTP** | Request builder, authentication, common IoT endpoint probe |
| **CoAP** | GET / PUT / POST / DELETE, resource discovery, multicast discovery |
| **Discovery** | TCP scan with protocol fingerprinting, Mitsubishi CPU model over MC Protocol / SLMP (1E and 3E frames, TCP and UDP, read-only), EtherNet/IP identity, BACnet/IP Who-Is, SSDP / UPnP |

The scanner identifies services from **what they answer**, not just the port number. A Modbus device on port 5020 is reported as Modbus; an open port that cannot be confirmed is marked as unverified.

<details>
<summary>More screenshots</summary>

**MQTT live topics**
![MQTT client](docs/mqtt.png)

**OPC UA address space**
![OPC UA client](docs/opcua.png)

</details>

## Engineering highlights

- **Fast but gentle scanning.** Connection attempts and fingerprinting have separate concurrency limits, and ports are spread across hosts so a single PLC is not flooded. A 256-address, 6-port loopback scan went from 6.4 s to 3.4 s.
- **Near-zero idle cost.** Idle CPU went from about 15% to 0.3% of one core on a Windows 11 laptop, measured across the app and its WebView2 processes.
- **Bounded memory under load.** MQTT messages are pulled in batches from a capped buffer. The UI was exercised with a simulated 1,500 messages/s across 1,200 topics.
- **Tested against real protocol servers.** Integration tests run the client code against live OPC UA, MQTT, Modbus, CoAP and HTTP servers in CI, not only against mocks.
- **English and Indonesian.** Switch from the globe menu in the header. Scan results and error messages already on screen change language too.
- **Readable on the shop floor.** Light, dark and automatic themes from the header. Red is reserved for faults, so an OFF coil or an idle connection stays neutral.
- **Cautious with equipment.** OPC UA writes and retained MQTT messages need confirmation. Unknown OPC UA server certificates are rejected until the user trusts them. Private keys stay in the user's own data folder.

## Architecture

```text
React + TypeScript UI  ──(Tauri IPC, strict CSP)──►  Rust backend (Tokio)
                                                     ├─ opc.rs        OPC UA client and scanner
                                                     ├─ mqtt.rs       MQTT session, buffer, broker check
                                                     ├─ modbus.rs     Modbus TCP reader and scanner
                                                     ├─ coap.rs       CoAP client
                                                     ├─ rest.rs       HTTP client and probe
                                                     └─ discovery.rs  TCP scan engine, BACnet, SSDP
```

## Supported platforms

| OS | Architecture | Minimum version |
|---|---|---|
| Windows | x86-64 | Windows 10 / 11 |
| Ubuntu | x86-64, arm64 | 22.04 LTS |
| Raspberry Pi OS | arm64 (64-bit) | Bookworm |

## Build from source

Requires [Node.js](https://nodejs.org), [Rust](https://rustup.rs) and the [Tauri prerequisites](https://tauri.app/start/prerequisites/).

```sh
npm ci
npm run tauri dev      # development
npm run tauri build    # release build and installers
```

Tests:

```sh
cd src-tauri
cargo test --lib
```

Integration tests need the servers in `tools/`: run `pip install -r tools/requirements.txt`, start each `tools/test_*.py`, then run `cargo test --lib -- --ignored --test-threads=1`.

## Project status

Version 0.2.0. Verified on Windows 11 and against software protocol servers. It has **not yet been validated on physical PLCs**, so try it on a test bench before using it near production equipment.

## Responsible use

Scan only networks and devices you own or have written permission to test.

## Author and contact

Created and maintained by [neocor7ex](https://github.com/neocor7ex). For questions, bug reports or work inquiries, please [open an issue](https://github.com/neocor7ex/iot-scanner/issues).

## License

[Apache License 2.0](LICENSE). If you redistribute this project or a derivative, keep the [NOTICE](NOTICE) file.
