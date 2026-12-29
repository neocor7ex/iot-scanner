//! Tes integrasi: butuh server uji di folder tools/ berjalan.
//! Jalankan: cargo test --lib -- --ignored --nocapture --test-threads=1

use crate::{coap, discovery, modbus, mqtt, rest};
use std::time::Duration;
use tauri::Manager;

#[tokio::test]
#[ignore = "butuh tools/test_modbus.py"]
async fn modbus_read_and_scan() {
    let p = |f, a, c, u| modbus::ModbusReadParams {
        host: "127.0.0.1".into(), port: 5020, unit_id: u, function: f, address: a, count: c, timeout_ms: 1000,
    };
    let r = modbus::modbus_read(p(3, 0, 4, 1)).await.unwrap();
    println!("FC3: {:?} | req {} | resp {}", r.registers, r.request_hex, r.response_hex);
    assert_eq!(r.registers, vec![100, 101, 102, 103]);
    let r = modbus::modbus_read(p(4, 2, 2, 1)).await.unwrap();
    assert_eq!(r.registers, vec![202, 203]);
    let r = modbus::modbus_read(p(1, 0, 4, 1)).await.unwrap();
    println!("FC1: {:?}", r.bits);
    assert_eq!(r.bits.len(), 4);
    assert!(modbus::modbus_read(p(5, 0, 1, 1)).await.is_err()); // write ditolak
    assert!(modbus::modbus_read(p(3, 0, 200, 1)).await.is_err()); // count > 125

    let hits = modbus::modbus_scan("127.0.0.1".into(), vec![5020], 1, 3, 500).await.unwrap();
    println!("SCAN: {hits:#?}");
    assert_eq!(hits.len(), 1);
    assert!(hits[0].units.iter().any(|u| u.unit_id == 1));
}

#[tokio::test]
#[ignore = "butuh tools/test_rest.py"]
async fn rest_request_and_probe() {
    let base = |m: &str, url: &str, auth: &str, secret: Option<&str>, body: Option<&str>| rest::RestParams {
        method: m.into(), url: url.into(), headers: vec![], auth_kind: auth.into(),
        auth_user: None, auth_secret: secret.map(String::from), body: body.map(String::from),
        timeout_ms: 3000, insecure_tls: false, follow_redirects: true,
    };
    let r = rest::rest_request(base("GET", "http://127.0.0.1:8099/api/v1/status", "none", None, None)).await.unwrap();
    println!("{} {}\n{}", r.status, r.status_text, r.body);
    assert_eq!(r.status, 200);
    assert!(r.body.contains("gateway-01"));
    assert_eq!(rest::rest_request(base("GET", "http://127.0.0.1:8099/secure", "none", None, None)).await.unwrap().status, 401);
    assert_eq!(rest::rest_request(base("GET", "http://127.0.0.1:8099/secure", "bearer", Some("secret"), None)).await.unwrap().status, 200);
    let r = rest::rest_request(base("POST", "http://127.0.0.1:8099/api/v1/echo", "none", None, Some("halo"))).await.unwrap();
    assert!(r.body.contains("halo"));
    assert!(rest::rest_request(base("GET", "ftp://x", "none", None, None)).await.is_err());
    let hits = rest::rest_probe("http://127.0.0.1:8099".into(), false).await.unwrap();
    println!("PROBE: {:?}", hits.iter().map(|h| (&h.path, h.status)).collect::<Vec<_>>());
    assert!(hits.iter().any(|h| h.path == "/health"));
    assert!(hits.iter().any(|h| h.path == "/api/v1/status"));
}

#[tokio::test]
#[ignore = "butuh tools/test_coap.py"]
async fn coap_request_discover_put() {
    let p = |m: &str, path: &str, payload: &str| coap::CoapParams {
        host: "127.0.0.1".into(), port: 5683, method: m.into(), path: path.into(),
        query: String::new(), payload: payload.into(), timeout_ms: 1500,
    };
    let r = coap::coap_request(p("GET", "/sensors/temp", "")).await.unwrap();
    println!("{r:?}");
    assert_eq!(r.code, "2.05 Content");
    assert_eq!(r.payload, "23.5");
    let res = coap::coap_discover("127.0.0.1".into(), 5683, 1500).await.unwrap();
    println!("{res:#?}");
    assert!(res.iter().any(|x| x.path == "/sensors/temp"));
    let r = coap::coap_request(p("PUT", "/actuators/led", "on")).await.unwrap();
    assert!(r.success);
    assert_eq!(coap::coap_request(p("GET", "/actuators/led", "")).await.unwrap().payload, "on");
    let r = coap::coap_request(p("GET", "/nope", "")).await.unwrap();
    assert_eq!(r.code, "4.04 Not Found");
}

#[tokio::test]
#[ignore = "butuh tools/test_mqtt.py"]
async fn mqtt_probe_and_session() {
    let params = || mqtt::MqttConnectParams {
        host: "127.0.0.1".into(), port: 1883, client_id: String::new(),
        username: None, password: None, tls: false, keep_alive_s: 30,
    };
    let r = mqtt::mqtt_probe(params(), 3000).await.unwrap();
    println!("PROBE: {} | version {:?} | {} topik", r.message, r.broker_version, r.topics.len());
    for t in r.topics.iter().take(8) {
        println!("  {} = {}", t.topic, t.sample);
    }
    assert!(r.accepted && r.anonymous);
    assert!(r.topics.iter().any(|t| t.topic.starts_with("factory/line1/")));

    let app = tauri::test::mock_app();
    app.manage(mqtt::MqttState::default());
    let st = app.state::<mqtt::MqttState>();
    mqtt::mqtt_connect(st.clone(), params()).await.unwrap();
    mqtt::mqtt_subscribe(st.clone(), "factory/#".into(), 0).await.unwrap();
    mqtt::mqtt_subscribe(st.clone(), "iot/test".into(), 1).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    mqtt::mqtt_publish(st.clone(), "iot/test".into(), "halo mqtt".into(), 1, false).await.unwrap();
    tokio::time::sleep(Duration::from_millis(2500)).await;
    let poll = mqtt::mqtt_poll(st.clone(), 0, 1000).await.unwrap().unwrap();
    println!("connected={} subs={:?} msgs={}", poll.connected, poll.subscriptions, poll.messages.len());
    assert!(poll.connected);
    assert!(poll.messages.iter().any(|m| m.topic == "factory/line1/temperature"));
    assert!(poll.messages.iter().any(|m| m.topic == "iot/test" && m.payload == "halo mqtt"));
    let last = poll.messages.last().unwrap().seq;
    assert!(mqtt::mqtt_poll(st.clone(), last, 1000).await.unwrap().unwrap().messages.len() <= 1);
    assert!(mqtt::mqtt_publish(st.clone(), "a/#".into(), "x".into(), 0, false).await.is_err());
    mqtt::mqtt_disconnect(st.clone()).await.unwrap();
    assert!(mqtt::mqtt_poll(st.clone(), 0, 1000).await.unwrap().is_none());

    // kredensial salah/port salah -> error jelas, tidak menggantung
    let mut bad = params();
    bad.port = 1;
    assert!(mqtt::mqtt_connect(st.clone(), bad).await.is_err());
}

#[tokio::test]
#[ignore = "butuh semua server uji"]
async fn discovery_scan_bacnet_ssdp() {
    let hits = discovery::iot_scan("127.0.0.1".into(), vec![1883, 4840, 5020, 8099], 500).await.unwrap();
    for h in &hits {
        println!("{}:{} {} | {} | verified={}", h.host, h.port, h.service, h.detail, h.verified);
    }
    assert!(hits.iter().any(|h| h.port == 1883 && h.verified && h.detail.contains("ANONIM")));
    assert!(hits.iter().any(|h| h.port == 4840 && h.verified));
    // port non-standar harus teridentifikasi dari isi respons
    assert!(hits.iter().any(|h| h.port == 5020 && h.verified && h.service == "Modbus TCP"));
    assert!(hits.iter().any(|h| h.port == 8099 && h.verified && h.service == "HTTP"));

    // perangkat BACnet palsu: balas I-Am untuk Who-Is
    let dev = tokio::net::UdpSocket::bind("127.0.0.1:47809").await.unwrap();
    tokio::spawn(async move {
        let mut b = [0u8; 64];
        if let Ok((_, from)) = dev.recv_from(&mut b).await {
            let mut p = vec![0x81, 0x0A, 0x00, 0x14, 0x01, 0x00, 0x10, 0x00, 0xC4];
            p.extend_from_slice(&((8u32 << 22) | 4242).to_be_bytes());
            p.extend_from_slice(&[0x22, 0x05, 0xC4, 0x91, 0x03, 0x22, 0x01, 0x04]);
            let _ = dev.send_to(&p, from).await;
        }
    });
    let devs = discovery::bacnet_whois("127.0.0.1".into(), 47809, 1000).await.unwrap();
    println!("BACNET: {devs:?}");
    assert_eq!(devs.len(), 1);
    assert_eq!(devs[0].device_instance, 4242);

    let s = discovery::ssdp_discover(1200).await;
    println!("SSDP: {:?}", s.as_ref().map(|v| v.len()));
    assert!(s.is_ok());
}

/// Subnet loopback: hanya 127.0.0.1 yang punya layanan; mengukur waktu scan 254 host kosong.
#[tokio::test]
#[ignore = "butuh semua server uji"]
async fn discovery_scan_subnet() {
    let t = std::time::Instant::now();
    let hits = discovery::iot_scan("127.0.0.0/24".into(), vec![1883, 4840, 5020, 8099, 102, 44818], 500).await.unwrap();
    println!("SUBNET: {} hit dalam {:.1} s", hits.len(), t.elapsed().as_secs_f32());
    let found: Vec<u16> = hits.iter().filter(|h| h.host == "127.0.0.1" && h.verified).map(|h| h.port).collect();
    assert_eq!(found, vec![1883, 4840, 5020, 8099]);
}
