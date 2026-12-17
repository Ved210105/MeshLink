//! Live screen sharing (optional, E2E encrypted over Noise/TCP).

use serde::{Deserialize, Serialize};

use super::ImageFormat;
use crate::BBytes;

/// Maximum encoded size of a single screen-share frame (512 KiB).
pub const MAX_SCREEN_FRAME_BYTES: usize = 512 * 1024;

open_enum! {
    pub enum ScreenAction {
        /// Sharer announces a live screen stream has started.
        StartOffer = 1,
        /// Sharer or viewer ends the active screen stream.
        Stop = 2,
        /// Viewer asks a peer to start sharing its screen.
        RequestStart = 3,
    }
}

/// `SCREEN_CTL` (0x64, optional): control messages for live screen sharing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenControl {
    pub action: ScreenAction,
    pub width: u16,
    pub height: u16,
    pub fps: u8,
}

/// `SCREEN_FRAME` (0x65, optional, bulk priority): one encoded video/screen frame (JPEG/WebP/PNG).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenFrame {
    pub seq: u32,
    pub width: u16,
    pub height: u16,
    pub format: ImageFormat,
    pub data: BBytes<MAX_SCREEN_FRAME_BYTES>,
}
