//! Hub / device actions.

use serde::{Deserialize, Serialize};

use super::{Battery, Text};

/// `RING` (0x70): find-my-device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ring {
    pub start: bool,
}

open_enum! {
    pub enum ActionKind {
        LockScreen = 1,
        OpenUrl = 2,
        MediaPlayPause = 3,
        MediaNext = 4,
        MediaPrevious = 5,
    }
}

/// `ACTION` (0x71, OPTIONAL).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Action {
    pub kind: ActionKind,
    pub arg: Option<Text>,
}

open_enum! {
    pub enum NetworkKind {
        None = 0,
        Wifi = 1,
        Cellular = 2,
        Ethernet = 3,
        P2pGroup = 4,
    }
}

/// `STATUS` (0x72, OPTIONAL).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Status {
    pub battery: Option<Battery>,
    pub network: NetworkKind,
    /// 0–4 bars.
    pub signal: Option<u8>,
}
