# MeshLink

[![CI](https://github.com/Ved210105/MeshLink/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Ved210105/MeshLink/actions/workflows/ci.yml)

**An encrypted, serverless device mesh for macOS, Windows 11 and Android.**
No cloud, no account, no server: your Mac, Windows PC, Android phone and Android tablet talk to each
other directly over the local network, and every link is end-to-end encrypted.

![MeshLink desktop hub on macOS: connection status, quick actions and the device roster](docs/screenshots/meshlink-desktop-hub.png)

<sub>Desktop hub on macOS (egui, dark theme). Android phone and tablet screenshots coming soon.</sub>

## What it does

- **Shared clipboard** across all four devices: text and images, with history, thumbnails and
  one-click re-copy.
- **Calls and SMS from the desktop**: answer or decline phone calls, send a "busy" SMS or a reply.
- **Notification mirroring** with one-time-password detection, so login codes can be copied on the desktop.
- **One-tap phone hotspot**: when the laptop is off Wi-Fi, a signed Bluetooth LE command wakes the
  phone, which starts a Wi-Fi Direct group and sends the join details back, encrypted.
- **QR pairing**: a 120-second pairing code using a Noise `XXpsk3` handshake.
- **Adaptive UI**: phone and tablet layouts on Android (Material 3), and a tray app with a hub window on desktop.

## Architecture

```
 macOS agent (Rust) ◀──Noise/TCP──▶ Windows agent (Rust) ◀──Noise/TCP──▶ Android phone (Kotlin + Rust .so)
          ▲                                   ▲                                      ▲
          └────────────── Noise/TCP ──────────┴──────── Android tablet (Kotlin + Rust .so) ◀── BLE wake
 Discovery: mDNS  _meshlink._tcp.local      Off-LAN: BLE GATT wake → phone hosts a P2P group
```

- **One protocol implementation, in Rust, everywhere.** `core-protocol` (framing, crypto, session
  engine) compiles into the desktop agents and into Android as a native library via UniFFI. Kotlin is
  only a thin adapter to Android APIs, so there are never two wire implementations drifting apart.
- **TCP + Noise (AES-256-GCM)** rather than QUIC for v1. The framing is transport-agnostic.
- **Mobile platform limits are designed around, not fought.** It uses sanctioned Android paths (Quick
  Settings tile, share target, notification `RemoteInput`, Wi-Fi Direct), and privileged modes (ADB
  helper) are opt-in.

| Crate / module | Role |
|---|---|
| `core-protocol/crates/meshlink-proto` | Pure types and codec, no I/O, `#![forbid(unsafe_code)]`, golden byte-exact fixtures |
| `core-protocol/crates/meshlink-crypto` | Noise handshakes, device identity, AES-256-GCM |
| `core-protocol/crates/meshlink-engine` | Session engine: clipboard, files, calls, hotspot |
| `core-protocol/crates/meshlink-ffi` | UniFFI bindings for Android |
| `desktop-agent` | macOS / Windows tray agent (`egui`), platform adapters |
| `android-app` | Kotlin + Jetpack Compose app and background service |

The full design is in [ARCHITECTURE_PLAN.md](ARCHITECTURE_PLAN.md).

## Measured performance

Measured on real hardware with release builds. Method and raw numbers are in [`docs/measurements`](docs/measurements).

| Target | Metric | Budget | Measured |
|---|---|---|---|
| macOS agent (Apple Silicon), idle, 1 peer | memory (`phys_footprint`) | ≤ 15 MB | 9.4 MB (down from 17 MB) |
| macOS agent, idle, 1 peer | CPU over 120 s | ≤ 0.5 % | 0.23 % |
| macOS agent | stripped binary | ≤ 8 MB | 4.9 MB |
| Windows agent (x86_64, static CRT) | stripped binary | ≤ 8 MB | 5.5 MB |
| Android service (Galaxy Tab S9 FE, 1 peer) | total PSS | ≤ 35 MB | 24.0 MB |
| Android APK (arm64-v8a, release, R8) | size | ≤ 10 MB | 4.7 MB |

## Build

See [SETUP_GUIDE.md](SETUP_GUIDE.md). Quick check:

```bash
cargo test --workspace
cargo build --release -p meshlink-agent
```

Android release signing reads `android-app/keystore.properties` (not in git) or the environment
variables `MESHLINK_KEYSTORE`, `MESHLINK_STORE_PASSWORD`, `MESHLINK_KEY_ALIAS` and `MESHLINK_KEY_PASSWORD`.
Prebuilt binaries are published on the Releases page.

## How it was built

Designed and built by Ved Suthar, with CLI coding agents used in parallel for implementation and
review. [`AGENTS.md`](AGENTS.md) holds the agent instructions and budgets.

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
