//! Notification mirroring (phone → others) and actions (others → phone).

use serde::{Deserialize, Serialize};

use super::{ShortText, Text};
use crate::{BBytes, BVec};

/// One notification action button.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotifActionDesc {
    pub title: ShortText,
    /// Action accepts free-text reply (`RemoteInput`).
    pub is_reply: bool,
}

/// `NOTIF_POST` (0x20).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NotifPost {
    pub key: Text,
    pub app_package: ShortText,
    pub app_name: ShortText,
    pub title: Text,
    pub text: Text,
    pub when_unix_ms: u64,
    pub actions: BVec<NotifActionDesc, 8>,
    pub icon_sha256: Option<[u8; 32]>,
}

/// `NOTIF_REMOVED` (0x21).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotifRemoved {
    pub key: Text,
}

/// `NOTIF_ACTION` (0x22).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotifAction {
    pub key: Text,
    pub action_index: u8,
    pub reply: Option<Text>,
}

/// `NOTIF_ICON` (0x23, optional): phone → others — small PNG app icon cached by package / hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotifIcon {
    pub app_package: ShortText,
    pub sha256: [u8; 32],
    pub png_bytes: BBytes<32_768>,
}
