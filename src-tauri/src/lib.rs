mod coap;
#[cfg(test)]
mod e2e_tests;
mod discovery;
mod modbus;
mod mqtt;
mod opc;
mod rest;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(opc::OpcState::default())
        .manage(mqtt::MqttState::default())
        .invoke_handler(tauri::generate_handler![
            opc::opc_get_endpoints,
            opc::opc_connect,
            opc::opc_disconnect,
            opc::opc_status,
            opc::opc_browse,
            opc::opc_read_values,
            opc::opc_read_attributes,
            opc::opc_scan,
            opc::opc_monitor_add,
            opc::opc_monitor_remove,
            opc::opc_monitor_values,
            opc::opc_write,
            mqtt::mqtt_connect,
            mqtt::mqtt_disconnect,
            mqtt::mqtt_poll,
            mqtt::mqtt_subscribe,
            mqtt::mqtt_unsubscribe,
            mqtt::mqtt_publish,
            mqtt::mqtt_clear,
            mqtt::mqtt_probe,
            modbus::modbus_read,
            modbus::modbus_scan,
            rest::rest_request,
            rest::rest_probe,
            coap::coap_request,
            coap::coap_discover,
            coap::coap_multicast,
            discovery::iot_scan,
            discovery::bacnet_whois,
            discovery::ssdp_discover
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
