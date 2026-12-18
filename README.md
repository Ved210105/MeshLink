# MeshLink

[![CI](https://github.com/Ved210105/MeshLink/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Ved210105/MeshLink/actions/workflows/ci.yml)

MeshLink shares clipboard text and images between paired devices on a local network.
The desktop agent targets Apple Silicon Macs and x86_64 Windows 11 PCs. The Android
app runs on phones and tablets.

![MeshLink desktop hub on macOS](docs/screenshots/meshlink-desktop-hub.png)

## How it works

Devices discover peers with mDNS. QR pairing uses Noise `XXpsk3`, and paired
devices reconnect using Noise `IK`. The Rust engine carries encrypted messages
over TCP. Android calls the same engine through UniFFI.

The desktop hub includes clipboard history, file transfers and mirrored Android
notifications. Phone features include call controls and SMS. Availability depends
on Android permissions and the app flavor.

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

These are results from **2026-11-24**. The [macOS follow-up](docs/measurements/2026-11-24-idle-footprint.md)
compares two builds with the popup closed. The [sync report](docs/measurements/2026-11-24-sync-fix.md)
records Android measurements, Windows binary size and clipboard tests.

| Target | Metric | Budget | Measured |
|---|---|---|---|
| macOS agent (Apple Silicon), idle, 1 peer | memory (`phys_footprint`) | ≤ 15 MB | 9.4 MB (down from 17 MB) |
| macOS agent, idle, 1 peer | CPU over 120 s | ≤ 0.5 % | 0.23 % |
| macOS agent | stripped binary | ≤ 8 MB | 4.9 MB |
| Windows agent (x86_64, static CRT) | stripped binary | ≤ 8 MB | 5.5 MB |
| Android service (Galaxy Tab S9 FE, 1 peer) | total PSS | ≤ 35 MB | 24.0 MB |
| Android APK (arm64-v8a, release, R8) | size | ≤ 10 MB | 4.7 MB |

## Known limitations

- The sync report covers a Mac, Galaxy S23 Ultra and Galaxy Tab S9 FE. Windows runtime
  behavior and four-device sync still need testing on hardware.
- The macOS CPU sample used one peer. Four-peer idle load and the 8K screenshot
  memory peak remain unmeasured.
- Silent Android clipboard sync can require renewed log access after an update.
  The Play and Full builds have different permissions.

## Build

Use the Rust toolchain pinned in `rust-toolchain.toml`. From the workspace root:

```sh
cargo test --workspace
cargo build --release -p meshlink-agent
```

For Android, use JDK 21 and Android SDK platform 34. The debug build uses the
checked-in native libraries and needs no release credentials.

```sh
cd android-app
./gradlew :app:assembleFullDebug
```

See the [setup guide](SETUP_GUIDE.md) for native builds and device setup.
For release signing, use a local `android-app/keystore.properties` or
`MESHLINK_KEYSTORE`, `MESHLINK_STORE_PASSWORD`, `MESHLINK_KEY_ALIAS` and
`MESHLINK_KEY_PASSWORD`. Keep keys and passwords out of Git.

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.
