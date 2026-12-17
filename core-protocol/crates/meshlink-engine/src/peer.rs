//! Paired peer table and deterministic link election (ARCHITECTURE_PLAN.md §2.1).

use std::collections::BTreeMap;
use std::net::SocketAddr;

use meshlink_proto::msg::Platform;
use meshlink_proto::DeviceId;
use serde::{Deserialize, Serialize};

use crate::EngineError;

/// A paired peer persisted across restarts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairedPeer {
    pub device_id: DeviceId,
    pub public_key: [u8; 32],
    pub name: String,
    pub platform: Platform,
    /// 32-byte pairwise key derived from the pairing Noise handshake hash (for BLE wake).
    pub pair_key: [u8; 32],
    pub last_addr: Option<SocketAddr>,
}

/// Deterministic link election (ARCHITECTURE_PLAN.md §2.1):
/// the device with the lexicographically smaller `DeviceId` dials; the other accepts.
pub fn should_dial(local: DeviceId, remote: DeviceId) -> bool {
    local < remote
}

/// In-memory + serializable table of paired peers.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct PeerTable {
    peers: BTreeMap<DeviceId, PairedPeer>,
}

impl PeerTable {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, peer: PairedPeer) {
        self.peers.insert(peer.device_id, peer);
    }

    pub fn remove(&mut self, id: &DeviceId) -> Option<PairedPeer> {
        self.peers.remove(id)
    }

    pub fn get(&self, id: &DeviceId) -> Option<&PairedPeer> {
        self.peers.get(id)
    }

    pub fn get_mut(&mut self, id: &DeviceId) -> Option<&mut PairedPeer> {
        self.peers.get_mut(id)
    }

    pub fn find_by_public_key(&self, pk: &[u8; 32]) -> Option<&PairedPeer> {
        let id = DeviceId::from_public_key(pk);
        self.peers.get(&id).filter(|p| &p.public_key == pk)
    }

    pub fn iter(&self) -> impl Iterator<Item = &PairedPeer> {
        self.peers.values()
    }

    pub fn len(&self) -> usize {
        self.peers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.peers.is_empty()
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, EngineError> {
        postcard::to_allocvec(self)
            .map_err(|e| EngineError::Proto(meshlink_proto::ProtoError::from(e)))
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, EngineError> {
        postcard::from_bytes(bytes)
            .map_err(|e| EngineError::Proto(meshlink_proto::ProtoError::from(e)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_election_is_antisymmetric() {
        let a = DeviceId([1; 16]);
        let b = DeviceId([2; 16]);
        assert!(should_dial(a, b));
        assert!(!should_dial(b, a));
        assert!(!should_dial(a, a));
    }

    #[test]
    fn peer_table_roundtrip() {
        let mut t = PeerTable::new();
        let pk = [7u8; 32];
        let id = DeviceId::from_public_key(&pk);
        t.insert(PairedPeer {
            device_id: id,
            public_key: pk,
            name: "Pixel Phone".into(),
            platform: Platform::AndroidPhone,
            pair_key: [9u8; 32],
            last_addr: Some("192.168.1.50:47820".parse().unwrap()),
        });
        let raw = t.to_bytes().unwrap();
        let t2 = PeerTable::from_bytes(&raw).unwrap();
        assert_eq!(t2.get(&id).unwrap().name, "Pixel Phone");
    }
}
