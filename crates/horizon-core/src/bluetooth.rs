use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct BluetoothDevice {
    pub name: String,
    pub battery: Option<u8>,
    /// "earbuds" | "headphones" | "mouse" | "keyboard" | "gamepad" | "speaker" | "generic"
    pub kind: String,
}

pub fn classify_device_kind(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if lower.contains("buds")
        || lower.contains("airpods")
        || lower.contains("earbud")
        || lower.contains("pods")
        || lower.contains("wf-")
        || lower.contains("freebuds")
        || lower.contains("ear (")
    {
        return "earbuds".to_string();
    }
    if lower.contains("headphone")
        || lower.contains("headset")
        || lower.contains("wh-")
        || lower.contains("arctis")
        || lower.contains("kraken")
        || lower.contains("cloud")
        || lower.contains("bose")
        || lower.contains("sennheiser")
        || lower.contains("marshall")
        || lower.contains("hyperx")
        || lower.contains("corsair")
        || lower.contains("auricular")
        || lower.contains("cascos")
    {
        return "headphones".to_string();
    }
    if lower.contains("mouse")
        || lower.contains("ratón")
        || lower.contains("raton")
        || lower.contains("mx master")
        || lower.contains("mx anywhere")
        || lower.contains("superlight")
        || lower.contains("viper")
        || lower.contains("deathadder")
        || lower.contains("basilisk")
        || lower.contains("g pro")
        || lower.contains("g305")
        || lower.contains("g502")
    {
        return "mouse".to_string();
    }
    if lower.contains("keyboard")
        || lower.contains("teclado")
        || lower.contains("keychron")
        || lower.contains("mx keys")
        || lower.contains("k380")
        || lower.contains("huntsman")
    {
        return "keyboard".to_string();
    }
    if lower.contains("wireless controller")
        || lower.contains("game controller")
        || lower.contains("pro controller")
        || lower.contains("joy-con")
        || lower.contains("xbox")
        || lower.contains("dualsense")
        || lower.contains("dualshock")
        || lower.contains("gamepad")
        || lower.contains("mando")
        || lower.contains("8bitdo")
        || lower.contains("gulikit")
    {
        return "gamepad".to_string();
    }
    if lower.contains("speaker")
        || lower.contains("altavoz")
        || lower.contains("soundbar")
        || lower.contains("jbl")
        || lower.contains("boom")
        || lower.contains("echo")
    {
        return "speaker".to_string();
    }
    "generic".to_string()
}

#[cfg(any(windows, test))]
fn is_bluetooth_instance_id(id: &str) -> bool {
    let upper = id.trim().to_ascii_uppercase();
    upper.starts_with("BTHENUM\\")
        || upper.starts_with("BTHLE\\")
        || upper.starts_with("BTHLEDEVICE\\")
}

#[cfg(any(windows, test))]
fn is_valid_peripheral_container(cid: &[u8; 16]) -> bool {
    const ZERO_GUID: [u8; 16] = [0u8; 16];
    const PC_BASE_CONTAINER: [u8; 16] = [
        0, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
    ];
    *cid != ZERO_GUID && *cid != PC_BASE_CONTAINER
}

#[cfg(any(windows, test))]
fn is_wireless_xinput_battery_type(batt_type: u8) -> bool {
    // BATTERY_TYPE_ALKALINE = 2, BATTERY_TYPE_NIMH = 3
    // Strictly rejects DISCONNECTED (0), WIRED / USB dongle (1), UNKNOWN (255).
    batt_type == 2 || batt_type == 3
}

#[cfg(windows)]
fn read_bluetooth_devices_win() -> Vec<BluetoothDevice> {
    use std::collections::HashSet;
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        DIGCF_ALLCLASSES, DIGCF_PRESENT, HDEVINFO, SP_DEVINFO_DATA, SetupDiDestroyDeviceInfoList,
        SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, SetupDiGetDeviceInstanceIdW,
        SetupDiGetDevicePropertyW,
    };
    use windows::Win32::Devices::Properties::{
        DEVPKEY_Device_FriendlyName, DEVPROPKEY, DEVPROPTYPE,
    };
    use windows::Win32::UI::Input::XboxController::{
        BATTERY_DEVTYPE_GAMEPAD, BATTERY_LEVEL_EMPTY, BATTERY_LEVEL_FULL, BATTERY_LEVEL_LOW,
        BATTERY_LEVEL_MEDIUM, XINPUT_BATTERY_INFORMATION, XINPUT_STATE,
        XInputGetBatteryInformation, XInputGetState,
    };
    use windows::core::GUID;

    const DEVPKEY_BT_BATTERY: DEVPROPKEY = DEVPROPKEY {
        fmtid: GUID::from_u128(0x104EA319_6EE2_4701_BD47_8DDBF425BBE5),
        pid: 2,
    };
    const DEVPKEY_CONTAINER_ID: DEVPROPKEY = DEVPROPKEY {
        fmtid: GUID::from_u128(0x8C7ED206_3F8A_4827_B3AB_AE9E1FAEFC6C),
        pid: 2,
    };
    const DEVPKEY_IS_CONNECTED: DEVPROPKEY = DEVPROPKEY {
        fmtid: GUID::from_u128(0x83DA6326_97A6_4088_9453_A1923F573B29),
        pid: 15,
    };

    let read_friendly_name = |hdev: HDEVINFO, info: &SP_DEVINFO_DATA| -> Option<String> {
        let mut name_buf = [0u8; 512];
        let mut name_type = DEVPROPTYPE(0);
        let mut name_size = 0u32;
        unsafe {
            if SetupDiGetDevicePropertyW(
                hdev,
                info,
                &DEVPKEY_Device_FriendlyName,
                &mut name_type,
                Some(&mut name_buf),
                Some(&mut name_size),
                0,
            )
            .is_err()
            {
                return None;
            }
        }
        let u16_len = (name_size as usize / 2).min(name_buf.len() / 2);
        let wide: Vec<u16> = name_buf[..u16_len * 2]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|&w| w != 0)
            .collect();
        let raw_name = String::from_utf16_lossy(&wide).trim().to_string();
        let clean = raw_name
            .replace(" Hands-Free AG Audio", "")
            .replace(" Hands-Free AG", "")
            .replace(" Hands-Free", "")
            .replace(" Avrcp Transport", "")
            .replace(" Transporte AVRCP", "")
            .replace(" Stereo", "")
            .replace(" manos libres", "")
            .trim()
            .to_string();
        if clean.is_empty() { None } else { Some(clean) }
    };

    let mut connected_containers: HashSet<[u8; 16]> = HashSet::new();
    let mut disconnected_containers: HashSet<[u8; 16]> = HashSet::new();
    let mut battery_candidates: Vec<([u8; 16], String, u8)> = Vec::new();
    let mut bt_gamepad_name: Option<String> = None;

    unsafe {
        if let Ok(hdevinfo) =
            SetupDiGetClassDevsW(None, None, None, DIGCF_ALLCLASSES | DIGCF_PRESENT)
        {
            let mut idx = 0u32;
            loop {
                let mut dev_info = SP_DEVINFO_DATA {
                    cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
                    ..Default::default()
                };
                if SetupDiEnumDeviceInfo(hdevinfo, idx, &mut dev_info).is_err() {
                    break;
                }
                idx += 1;

                let mut inst_buf = [0u16; 512];
                let mut inst_req = 0u32;
                let has_inst = SetupDiGetDeviceInstanceIdW(
                    hdevinfo,
                    &dev_info,
                    Some(&mut inst_buf),
                    Some(&mut inst_req),
                )
                .is_ok();
                if !has_inst {
                    continue;
                }
                let inst_len = inst_buf
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(inst_buf.len());
                let inst_id = String::from_utf16_lossy(&inst_buf[..inst_len]);
                if !is_bluetooth_instance_id(&inst_id) {
                    continue;
                }

                let mut cid_buf = [0u8; 16];
                let mut cid_type = DEVPROPTYPE(0);
                let has_cid = SetupDiGetDevicePropertyW(
                    hdevinfo,
                    &dev_info,
                    &DEVPKEY_CONTAINER_ID,
                    &mut cid_type,
                    Some(&mut cid_buf),
                    None,
                    0,
                )
                .is_ok()
                    && is_valid_peripheral_container(&cid_buf);

                let mut conn_buf = [0u8; 4];
                let mut conn_type = DEVPROPTYPE(0);
                let has_conn_prop = SetupDiGetDevicePropertyW(
                    hdevinfo,
                    &dev_info,
                    &DEVPKEY_IS_CONNECTED,
                    &mut conn_type,
                    Some(&mut conn_buf),
                    None,
                    0,
                )
                .is_ok();
                let is_connected = has_conn_prop && conn_buf[0] != 0;

                if has_cid {
                    if is_connected {
                        connected_containers.insert(cid_buf);
                    } else if has_conn_prop {
                        let upper_inst = inst_id.to_ascii_uppercase();
                        if upper_inst.starts_with("BTHENUM\\DEV_")
                            || upper_inst.starts_with("BTHLE\\DEV_")
                        {
                            disconnected_containers.insert(cid_buf);
                        }
                    }
                }

                let mut prop_type = DEVPROPTYPE(0);
                let mut batt_buf = [0u8; 4];
                let mut req_size = 0u32;
                let has_bt_battery = SetupDiGetDevicePropertyW(
                    hdevinfo,
                    &dev_info,
                    &DEVPKEY_BT_BATTERY,
                    &mut prop_type,
                    Some(&mut batt_buf),
                    Some(&mut req_size),
                    0,
                )
                .is_ok()
                    && req_size >= 1
                    && batt_buf[0] <= 100;

                if has_bt_battery && has_cid {
                    if let Some(clean_name) = read_friendly_name(hdevinfo, &dev_info) {
                        battery_candidates.push((cid_buf, clean_name, batt_buf[0]));
                    }
                } else if is_connected
                    && bt_gamepad_name.is_none()
                    && let Some(fname) = read_friendly_name(hdevinfo, &dev_info)
                {
                    let lower = fname.to_ascii_lowercase();
                    if classify_device_kind(&fname) == "gamepad"
                        && !lower.contains("bus")
                        && !lower.contains("lpc")
                        && !lower.contains("spi")
                        && !lower.contains("synthetic")
                        && !lower.contains("virtual")
                    {
                        bt_gamepad_name = Some(fname);
                    }
                }
            }
            let _ = SetupDiDestroyDeviceInfoList(hdevinfo);
        }
    }

    let mut devices = Vec::new();
    let mut emitted_containers: HashSet<[u8; 16]> = HashSet::new();
    let mut seen_names: HashSet<String> = HashSet::new();

    for (cid, clean_name, battery) in battery_candidates {
        if !connected_containers.contains(&cid)
            || disconnected_containers.contains(&cid)
            || !emitted_containers.insert(cid)
            || !seen_names.insert(clean_name.to_ascii_lowercase())
        {
            continue;
        }
        let kind = classify_device_kind(&clean_name);
        devices.push(BluetoothDevice {
            name: clean_name,
            battery: Some(battery),
            kind,
        });
    }

    if !devices.iter().any(|d| d.kind == "gamepad") {
        for slot in 0..4u32 {
            let mut state = XINPUT_STATE::default();
            if unsafe { XInputGetState(slot, &mut state) } != 0 {
                continue;
            }
            let mut batt = XINPUT_BATTERY_INFORMATION::default();
            let ok = unsafe {
                XInputGetBatteryInformation(slot, BATTERY_DEVTYPE_GAMEPAD, &mut batt)
            } == 0;
            // Strictly require real wireless battery (alkaline / NiMH). Plugged-in USB/2.4GHz
            // receivers report BATTERY_TYPE_WIRED + FULL even when the gamepad itself is off.
            if !ok || !is_wireless_xinput_battery_type(batt.BatteryType.0) {
                continue;
            }
            let pct = Some(match batt.BatteryLevel {
                x if x == BATTERY_LEVEL_EMPTY => 10,
                x if x == BATTERY_LEVEL_LOW => 35,
                x if x == BATTERY_LEVEL_MEDIUM => 70,
                x if x == BATTERY_LEVEL_FULL => 100,
                _ => 100,
            });
            let name = bt_gamepad_name
                .clone()
                .unwrap_or_else(|| format!("Mando {}", slot + 1));
            devices.push(BluetoothDevice {
                name,
                battery: pct,
                kind: "gamepad".to_string(),
            });
            break;
        }
    }

    devices
}

pub fn get_bluetooth_devices() -> Vec<BluetoothDevice> {
    #[cfg(windows)]
    {
        read_bluetooth_devices_win()
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_common_bt_peripherals() {
        assert_eq!(classify_device_kind("AirPods Pro"), "earbuds");
        assert_eq!(classify_device_kind("Sony WH-1000XM5"), "headphones");
        assert_eq!(classify_device_kind("MX Master 3S"), "mouse");
        assert_eq!(classify_device_kind("Keychron K2"), "keyboard");
        assert_eq!(classify_device_kind("Xbox Wireless Controller"), "gamepad");
        assert_eq!(classify_device_kind("JBL Flip 6"), "speaker");
        assert_eq!(classify_device_kind("Unknown Gadget"), "generic");
        assert_eq!(
            classify_device_kind("High Definition Audio Controller"),
            "generic"
        );
        assert_eq!(
            classify_device_kind("Intel(R) USB 3.10 eXtensible Host Controller"),
            "generic"
        );
    }

    #[test]
    fn filters_bluetooth_instance_ids_and_containers() {
        assert!(is_bluetooth_instance_id("BTHENUM\\Dev_AABBCCDDEEFF\\7&1234"));
        assert!(is_bluetooth_instance_id("BTHLE\\Dev_112233445566\\7&abcd"));
        assert!(is_bluetooth_instance_id("BTHLEDEVICE\\{0000180f-0000-1000-8000-00805f9b34fb}\\8&1"));
        assert!(!is_bluetooth_instance_id("PCI\\VEN_8086&DEV_1234\\3&11583659"));
        assert!(!is_bluetooth_instance_id("USB\\VID_046D&PID_C53F\\6&1234"));

        assert!(!is_valid_peripheral_container(&[0u8; 16]));
        assert!(!is_valid_peripheral_container(&[
            0, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
        ]));
        assert!(is_valid_peripheral_container(&[
            1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16,
        ]));
    }

    #[test]
    fn rejects_wired_and_disconnected_xinput_battery_types() {
        assert!(!is_wireless_xinput_battery_type(0)); // DISCONNECTED
        assert!(!is_wireless_xinput_battery_type(1)); // WIRED / USB dongle
        assert!(!is_wireless_xinput_battery_type(255)); // UNKNOWN
        assert!(is_wireless_xinput_battery_type(2)); // ALKALINE
        assert!(is_wireless_xinput_battery_type(3)); // NIMH
    }
}
