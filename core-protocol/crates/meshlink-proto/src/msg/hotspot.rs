//! Remote hotspot control (LAN path). The off-LAN BLE path uses [`crate::ble`].

use serde::{Deserialize, Serialize};

use crate::BStr;

open_enum! {
    pub enum HotspotAction {
        Start = 1,
        Stop = 2,
    }
}

open_enum! {
    pub enum HotspotMode {
        /// Wi-Fi Direct group with deterministic credentials (default, no internet).
        P2pGroup = 1,
        /// `WifiManager.startLocalOnlyHotspot` (random credentials, no internet).
        LocalOnly = 2,
        /// Real tethering via Shizuku / shell uid (internet).
        Tether = 3,
    }
}

open_enum! {
    pub enum WifiBand {
        Ghz2_4 = 1,
        Ghz5 = 2,
        Ghz6 = 3,
    }
}

/// `HOTSPOT_CMD` (0x50): others → phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotspotWakeCommand {
    pub action: HotspotAction,
    pub mode: HotspotMode,
}

/// `HOTSPOT_INFO` (0x51): phone → others (also the plaintext of the BLE `RESP` notification).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotspotInfo {
    pub ssid: BStr<32>,
    pub passphrase: BStr<63>,
    pub band: WifiBand,
    pub mode: HotspotMode,
    /// Group owner / gateway IPv4 (Android GO default 192.168.49.1).
    pub go_ipv4: [u8; 4],
    pub port: u16,
    pub expires_unix: u64,
}
