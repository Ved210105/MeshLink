//! File transfer. `FILE_DATA` chunks are raw [`super::Blob`]s on the offer's stream.

use serde::{Deserialize, Serialize};

use super::{ShortText, Text};
use crate::{BBytes, BStr, BVec};

/// `FILE_OFFER` (0x60).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileOffer {
    pub file_id: u64,
    /// Stream that will carry `FILE_DATA`.
    pub stream: u32,
    pub name: BStr<255>,
    pub size: u64,
    pub sha256: [u8; 32],
    pub mime: Option<ShortText>,
}

/// `FILE_ACCEPT` (0x61): `resume_offset` > 0 resumes a partial transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileAccept {
    pub file_id: u64,
    pub resume_offset: u64,
}

/// `FILE_DONE` (0x63).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileDone {
    pub file_id: u64,
    pub ok: bool,
    pub reason: Option<Text>,
}

/// Opaque location chosen by the sharing device; requesters only echo it back. Empty = top level.
pub type FsPath = BStr<1024>;

/// Largest thumbnail accepted in a [`FsThumbResp`].
pub const MAX_FS_THUMB: usize = 48 * 1024;

/// `FS_LIST_REQ` (0x66, OPTIONAL): list a shared folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsListReq {
    pub request_id: u32,
    pub path: FsPath,
    pub offset: u32,
    pub limit: u16,
}

/// One file or folder of a [`FsListResp`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsEntry {
    pub path: FsPath,
    pub name: BStr<255>,
    pub is_dir: bool,
    pub size: u64,
    pub modified_unix_ms: u64,
    /// `FS_THUMB_REQ` can return a preview.
    pub has_thumb: bool,
}

/// `FS_LIST_RESP` (0x67, OPTIONAL). Also reports a refused `FS_GET` through `error`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsListResp {
    pub request_id: u32,
    pub entries: BVec<FsEntry, 100>,
    pub more: bool,
    pub error: Option<Text>,
}

/// `FS_GET` (0x68, OPTIONAL): ask for one file. It arrives as a normal `FILE_OFFER`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsGet {
    pub request_id: u32,
    pub path: FsPath,
}

/// `FS_THUMB_REQ` (0x69, OPTIONAL).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsThumbReq {
    pub path: FsPath,
}

/// `FS_THUMB_RESP` (0x6a, OPTIONAL): small PNG preview; empty when there is none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsThumbResp {
    pub path: FsPath,
    pub png: BBytes<MAX_FS_THUMB>,
}
