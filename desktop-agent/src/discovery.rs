//! mDNS peer discovery and advertisement (`_meshlink._tcp.local.`, ARCHITECTURE_PLAN.md §2.1).

use std::net::{IpAddr, SocketAddr, UdpSocket};

use data_encoding::BASE32_NOPAD;
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use meshlink_crypto::fill_random;
use meshlink_engine::{EngineCommand, EngineHandle};
use meshlink_proto::msg::Caps;
use meshlink_proto::{DeviceId, PROTOCOL_VERSION};

/// DNS-SD service type.
pub const SERVICE_TYPE: &str = "_meshlink._tcp.local.";

/// Active mDNS daemon handle. Dropping it unregisters the service cleanly.
pub struct Discovery {
    daemon: ServiceDaemon,
    fullname: String,
}

impl Discovery {
    /// Register this node on `_meshlink._tcp.local.` with a random 8-char instance name
    /// (never leaking the user's device name in plaintext) and spawn a browser thread
    /// forwarding discovered peers to `engine`.
    pub fn start(
        local_id: DeviceId,
        port: u16,
        caps: Caps,
        engine: EngineHandle,
    ) -> Result<Self, String> {
        let daemon = ServiceDaemon::new().map_err(|e| format!("mdns daemon: {e}"))?;

        let mut rand_bytes = [0u8; 5];
        let _ = fill_random(&mut rand_bytes);
        let instance = BASE32_NOPAD.encode(&rand_bytes); // 8 random chars
        let host = format!("{instance}.local.");

        let properties = [
            ("v", PROTOCOL_VERSION.to_string()),
            ("id", local_id.to_base32()),
            ("k", format!("{:x}", caps.0)),
        ];

        let info = ServiceInfo::new(SERVICE_TYPE, &instance, &host, "", port, &properties[..])
            .map_err(|e| format!("mdns service info: {e}"))?
            .enable_addr_auto();
        let fullname = info.get_fullname().to_owned();
        daemon
            .register(info)
            .map_err(|e| format!("mdns register: {e}"))?;

        let receiver = daemon
            .browse(SERVICE_TYPE)
            .map_err(|e| format!("mdns browse: {e}"))?;

        std::thread::Builder::new()
            .name("meshlink-mdns".into())
            .spawn(move || {
                while let Ok(event) = receiver.recv() {
                    if let ServiceEvent::ServiceResolved(resolved) = event {
                        let Some(id_str) = resolved.get_property_val_str("id") else {
                            continue;
                        };
                        let Ok(peer_id) = DeviceId::from_base32(id_str) else {
                            continue;
                        };
                        if peer_id == local_id {
                            continue;
                        }
                        let port = resolved.get_port();
                        // Prefer IPv4 LAN addresses over link-local IPv6.
                        let chosen = resolved
                            .get_addresses()
                            .iter()
                            .copied()
                            .find(|ip| matches!(ip, IpAddr::V4(v4) if !v4.is_loopback()))
                            .or_else(|| resolved.get_addresses().iter().copied().next());
                        if let Some(ip) = chosen {
                            engine.send(EngineCommand::PeerDiscovered {
                                device_id: peer_id,
                                addr: SocketAddr::new(ip, port),
                            });
                        }
                    }
                }
            })
            .map_err(|e| format!("mdns thread: {e}"))?;

        Ok(Self { daemon, fullname })
    }
}

impl Drop for Discovery {
    fn drop(&mut self) {
        let _ = self.daemon.unregister(&self.fullname);
        let _ = self.daemon.shutdown();
    }
}

/// Best-effort discovery of the machine's primary LAN IPv4 address for QR pairing URIs.
/// Uses a non-transmitting UDP `connect` to a link-local/private route target (zero network packets sent).
pub fn local_lan_addrs(port: u16) -> Vec<SocketAddr> {
    let mut addrs = Vec::new();
    // Binding UDP and connecting to a LAN RFC1918 address queries the OS routing table without
    // sending any packet (and obeys AGENTS.md §2: no outbound non-LAN connections).
    if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
        if sock.connect("192.168.1.1:80").is_ok() || sock.connect("10.0.0.1:80").is_ok() {
            if let Ok(local) = sock.local_addr() {
                if !local.ip().is_loopback() && !local.ip().is_unspecified() {
                    addrs.push(SocketAddr::new(local.ip(), port));
                }
            }
        }
    }
    if addrs.is_empty() {
        addrs.push(SocketAddr::new(
            IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
            port,
        ));
    }
    addrs
}
