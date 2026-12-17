//! BLE central for "Turn On Phone Hotspot" (ARCHITECTURE_PLAN.md §5.2–§5.3).
//!
//! Scans for the phone's `MESHLINK_WAKE` GATT service via `btleplug`, writes an HMAC-signed
//! `WakeCmd(StartP2pGroup)` to `WAKE_CMD_CHAR_UUID`, and decrypts the `HotspotInfo` response
//! from `WAKE_RESP_CHAR_UUID`.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use btleplug::api::{Central, Manager as _, Peripheral as _, ScanFilter, WriteType};
use btleplug::platform::Manager;
use futures::StreamExt;
use meshlink_crypto::ble::{decrypt_hotspot_resp, sign_wake_cmd};
use meshlink_proto::ble::{WakeOp, WAKE_CMD_CHAR_UUID, WAKE_RESP_CHAR_UUID, WAKE_SERVICE_UUID};
use meshlink_proto::msg::HotspotInfo;
use meshlink_proto::DeviceId;
use uuid::Uuid;

/// Join the phone's Wi-Fi Direct / local-only hotspot (macOS: `networksetup`).
/// Returns `Ok(())` once the join command succeeded. Other OSes cannot join without a saved
/// profile, so they return an error and the UI shows the SSID + passphrase to join manually.
pub async fn join_hotspot(ssid: &str, passphrase: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let (ssid, passphrase) = (ssid.to_owned(), passphrase.to_owned());
        tokio::task::spawn_blocking(move || join_hotspot_macos(&ssid, &passphrase))
            .await
            .map_err(|e| format!("join task: {e}"))?
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (ssid, passphrase);
        Err("Automatic join is not available on this OS".to_owned())
    }
}

#[cfg(target_os = "macos")]
fn join_hotspot_macos(ssid: &str, passphrase: &str) -> Result<(), String> {
    use std::process::Command;
    let ports = Command::new("networksetup")
        .arg("-listallhardwareports")
        .output()
        .map_err(|e| format!("networksetup: {e}"))?;
    let text = String::from_utf8_lossy(&ports.stdout).into_owned();
    let mut device = None;
    let mut is_wifi = false;
    for line in text.lines() {
        if let Some(port) = line.strip_prefix("Hardware Port:") {
            let port = port.trim();
            is_wifi = port == "Wi-Fi" || port == "AirPort";
        } else if is_wifi {
            if let Some(d) = line.strip_prefix("Device:") {
                device = Some(d.trim().to_owned());
                break;
            }
        }
    }
    let device = device.ok_or_else(|| "No Wi-Fi interface found".to_owned())?;
    let out = Command::new("networksetup")
        .args(["-setairportnetwork", &device, ssid, passphrase])
        .output()
        .map_err(|e| format!("networksetup: {e}"))?;
    let msg = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    // `networksetup` exits 0 even on failure; it prints "Failed to join…" / "Could not…".
    if !out.status.success() || msg.contains("Failed") || msg.contains("Could not") {
        return Err(format!("Join failed: {}", msg.trim()));
    }
    Ok(())
}

/// Scan for the paired phone over BLE and send a signed hotspot wake command.
/// Returns the decrypted [`HotspotInfo`] if the phone notifies `RESP`, or a status message.
pub async fn send_hotspot_wake(
    local_id: DeviceId,
    phone_pair_key: [u8; 32],
    op: WakeOp,
) -> Result<HotspotInfo, String> {
    let service_uuid = Uuid::from_u128(WAKE_SERVICE_UUID);
    let cmd_uuid = Uuid::from_u128(WAKE_CMD_CHAR_UUID);
    let resp_uuid = Uuid::from_u128(WAKE_RESP_CHAR_UUID);

    let manager = Manager::new()
        .await
        .map_err(|e| format!("BLE manager init failed: {e}"))?;
    let adapters = manager
        .adapters()
        .await
        .map_err(|e| format!("BLE adapters query failed: {e}"))?;
    let central = adapters
        .into_iter()
        .next()
        .ok_or_else(|| "No Bluetooth adapter found".to_owned())?;

    central
        .start_scan(ScanFilter {
            services: vec![service_uuid],
        })
        .await
        .map_err(|e| format!("BLE scan start failed: {e}"))?;

    // Wait up to 4 seconds for the phone's low-power advertisement.
    let mut found = None;
    for _ in 0..8 {
        tokio::time::sleep(Duration::from_millis(500)).await;
        if let Ok(peripherals) = central.peripherals().await {
            for p in peripherals {
                if let Ok(Some(props)) = p.properties().await {
                    if props.services.contains(&service_uuid) {
                        found = Some(p);
                        break;
                    }
                }
            }
        }
        if found.is_some() {
            break;
        }
    }
    let _ = central.stop_scan().await;

    let peripheral = found.ok_or_else(|| {
        "Phone BLE wake advertisement not found (is phone off-LAN with MeshLink running?)"
            .to_owned()
    })?;

    peripheral
        .connect()
        .await
        .map_err(|e| format!("BLE connect failed: {e}"))?;
    peripheral
        .discover_services()
        .await
        .map_err(|e| format!("BLE service discovery failed: {e}"))?;

    let chars = peripheral.characteristics();
    let cmd_char = chars
        .iter()
        .find(|c| c.uuid == cmd_uuid)
        .cloned()
        .ok_or_else(|| "Phone missing WAKE_CMD characteristic".to_owned())?;
    let resp_char = chars
        .iter()
        .find(|c| c.uuid == resp_uuid)
        .cloned()
        .ok_or_else(|| "Phone missing WAKE_RESP characteristic".to_owned())?;

    peripheral
        .subscribe(&resp_char)
        .await
        .map_err(|e| format!("BLE subscribe RESP failed: {e}"))?;

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let wake_cmd = sign_wake_cmd(&phone_pair_key, op, local_id, now)
        .map_err(|e| format!("sign wake cmd: {e}"))?;

    peripheral
        .write(&cmd_char, &wake_cmd.to_bytes(), WriteType::WithResponse)
        .await
        .map_err(|e| format!("BLE write CMD failed: {e}"))?;

    // Await encrypted HotspotInfo notification (up to 6 s for P2P group creation).
    let mut notif_stream = peripheral
        .notifications()
        .await
        .map_err(|e| format!("BLE notifications stream: {e}"))?;

    let result = tokio::time::timeout(Duration::from_secs(10), async {
        // RESP arrives as `[index][total][bytes…]` notifications (ATT MTU may be tiny).
        let mut parts: Vec<Option<Vec<u8>>> = Vec::new();
        while let Some(notif) = notif_stream.next().await {
            if notif.uuid != resp_uuid || notif.value.len() < 3 {
                continue;
            }
            let (idx, total) = (usize::from(notif.value[0]), usize::from(notif.value[1]));
            if total == 0 || idx >= total {
                continue;
            }
            if parts.len() != total {
                parts = vec![None; total];
            }
            parts[idx] = Some(notif.value[2..].to_vec());
            if parts.iter().all(Option::is_some) {
                let whole: Vec<u8> = parts.into_iter().flatten().flatten().collect();
                return decrypt_hotspot_resp(&phone_pair_key, &whole)
                    .map_err(|e| format!("decrypt RESP failed: {e}"));
            }
        }
        Err("BLE notification stream ended before RESP".to_owned())
    })
    .await;

    let _ = peripheral.disconnect().await;

    match result {
        Ok(inner) => inner,
        Err(_) => Err("Timed out waiting for phone hotspot RESP notification".to_owned()),
    }
}
