# AGENTS.md — MeshLink

Rules for every human and AI agent working in this repository. Read this before touching code.
If a rule here conflicts with a task request, stop and ask; do not silently break a rule.

MeshLink is a **zero-cloud, peer-to-peer LAN ecosystem** linking 4 nodes (macOS, Windows 11,
Android phone, Android tablet) for universal clipboard (text + images), calls/SMS bridging,
remote hotspot, and a cross-device control hub. Full design: [`ARCHITECTURE_PLAN.md`](ARCHITECTURE_PLAN.md).

---

## 1. Hard resource budgets (release builds, measured — not estimated)

| Target | Metric | Budget |
|---|---|---|
| Desktop agent (macOS, Windows) | Idle resident memory (macOS `footprint` phys / Windows Private Working Set) | **≤ 15 MB** |
| Desktop agent | Idle CPU, 60 s average, 4 peers connected | **≤ 0.5 %** |
| Desktop agent | Transient peak while transcoding an 8K screenshot | ≤ 120 MB, back to ≤ 20 MB within 10 s |
| Desktop agent | Stripped binary size (per arch) | ≤ 8 MB |
| Android `:svc` process (foreground service) | Idle PSS (`dumpsys meminfo`) | **≤ 35 MB** |
| Android UI process | Must be fully killable; no work may depend on it being alive | — |
| Android APK | Per-ABI split size | ≤ 10 MB |
| Wakeups | No timer faster than 2 Hz anywhere in idle state | — |

A PR that regresses any budget **must** include a measurement and a justification, or it is rejected.
Measure with the commands in §6.

## 2. Tech stack (closed list — additions need a written justification in the PR)

**Shared core (Rust, edition 2021, MSRV pinned in `rust-toolchain.toml`)**
- `core-protocol/` crates: wire types + framing (`meshlink-proto`), Noise crypto (`meshlink-crypto`,
  `snow` with `25519_AESGCM_SHA256`), async engine (`meshlink-engine`, `tokio` **current_thread**
  runtime), FFI (`meshlink-ffi`, UniFFI) consumed by Android.
- Serialization: `serde` + `postcard` 1.x. Image: `image-webp`, `png`, `zune-*` decoders only.

**Desktop (`desktop-agent/`)** — one native Rust binary per OS (macOS: wrapped in a minimal `.app`
bundle with `LSUIElement=1`, required for notifications/Bluetooth/Location entitlements).
- `tokio`, `mdns-sd`, `arboard` (text only), `tray-icon` + `muda`, `winit` + `egui` + `egui_glow`
  (window created on demand, destroyed on close — never `eframe` kept alive in background),
  `btleplug` (BLE central), `objc2-*` (AppKit/CoreWLAN/UserNotifications), `windows` crate (Win32/WinRT).

**Android (`android-app/`)** — Kotlin 2.x, Jetpack Compose (UI process only), coroutines,
`minSdk 29`, `targetSdk` = latest stable. Manual DI (no Hilt/Dagger). QR: `play-services-code-scanner`.

**Banned outright:** Electron, Tauri, any WebView/Chromium wrapper, Python, JVM on desktop, Node,
Firebase/GMS cloud APIs, analytics/telemetry/crash-upload SDKs, HTTP clients (`reqwest`, `hyper`,
OkHttp, Retrofit), CameraX/ML Kit, Hilt, multi-threaded tokio runtime in the desktop agent,
any outbound connection to a non-LAN / non-link-local address.

## 3. Shared binary protocol rules (`core-protocol/`)

1. **Single source of truth.** The wire format is defined only in `core-protocol/crates/meshlink-proto`.
   Android uses it through `meshlink-ffi`; Kotlin never hand-parses protocol bytes.
2. **Frame header is frozen** (16 bytes, little-endian): `ver:u8 | type:u8 | flags:u16 | stream:u32 | seq:u32 | len:u32`.
   Changing it requires bumping `PROTOCOL_VERSION` and a migration note in `docs/protocol.md`.
3. Every frame travels inside a Noise transport message (≤ 65 535 bytes incl. 16-byte tag).
   Payloads larger than one frame are chunked on a stream (`flags.MORE`). No plaintext on the wire, ever —
   the only unencrypted traffic is mDNS advertisements and BLE advertising (no user data in either).
4. **Compatibility:** message types are append-only. New optional messages set `flags.OPTIONAL`;
   receivers ignore unknown `OPTIONAL` types and reply `ERROR(UnknownType)` to unknown mandatory ones.
   `postcard` structs may only gain fields at the end wrapped in `Option<_>` with `#[serde(default)]`.
5. **Golden vectors:** every message type has a byte-exact fixture in `core-protocol/tests/golden/`.
   Changing a fixture = wire break = version bump. `cargo test -p meshlink-proto` must pass.
6. Limits are enforced on decode before allocation: `len ≤ 65 519`, blob ≤ 256 MiB, text clip ≤ 4 MiB,
   string fields ≤ 4 KiB. Malformed input closes the session; it never panics (`cargo fuzz` target exists).
7. Crypto: Noise `XXpsk3` for QR pairing, `XX` + 6-digit SAS for camera-less pairing, `IK` for reconnect.
   AES-256-GCM, X25519, SHA-256. Rekey every 1 h or 2^20 messages. No custom crypto primitives.
8. Private keys are stored only in OS secure storage (Keychain / DPAPI / Android Keystore-wrapped).

## 4. Coding rules

- Rust: `#![forbid(unsafe_code)]` everywhere except `desktop-agent/src/platform/**` and `meshlink-ffi`,
  where each `unsafe` block carries a `// SAFETY:` comment. No `unwrap()`/`expect()` outside tests and `main` setup.
- Event-driven over polling. The only allowed poll is macOS `NSPasteboard.changeCount` (≤ 2 Hz, with timer leeway).
- Large blobs are streamed and passed through **encoded** (PNG/JPEG bytes); never decode to RGBA
  unless a format conversion is strictly required, and drop the raster immediately after.
- Android: all long-lived work lives in `MeshService` (`foregroundServiceType="connectedDevice"`,
  process `:svc`). No Compose, no `androidx.lifecycle` ViewModels in `:svc`.
- Respect clipboard privacy markers: macOS `org.nspasteboard.ConcealedType`/`TransientType`, Windows
  `ExcludeClipboardContentFromMonitorProcessing`, Android `ClipDescription.EXTRA_IS_SENSITIVE`.
- Logging: local only, no PII (phone numbers/message bodies are redacted in logs).

## 5. Repository layout

```
/core-protocol    Rust workspace members: meshlink-proto, meshlink-crypto, meshlink-engine, meshlink-ffi
/desktop-agent    Rust binary (macOS + Windows), packaging/ for .app bundle and Windows installer
/android-app      Gradle project (phone + tablet, one APK, capability-gated features)
/docs             protocol.md, threat-model.md, measurements/
/tools            adb-helper.sh / adb-helper.ps1, bench scripts
```

## 6. Verification commands (run before every commit; CI runs the same)

```bash
# Rust (repo root — Cargo workspace covers core-protocol/* and desktop-agent)
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p meshlink-proto --test golden        # wire-format lock

# Android FFI library (requires cargo-ndk + NDK)
cargo ndk -t arm64-v8a -t x86_64 -o android-app/app/src/main/jniLibs build --release -p meshlink-ffi

# Android
cd android-app && ./gradlew assembleDebug
cd android-app && ./gradlew testDebugUnitTest lintDebug
```

Resource measurement (attach output to PRs that touch hot paths):

```bash
# macOS
footprint -p meshlink-agent ; top -pid $(pgrep meshlink-agent) -l 60 -stats cpu | tail -n 59
# Windows (PowerShell)
Get-Process meshlink-agent | Select-Object PrivateMemorySize64, WorkingSet64, CPU
# Android
adb shell dumpsys meminfo dev.meshlink:svc | grep -E "TOTAL PSS|TOTAL:"
```

On this Linux CI container, desktop targets are checked with `cargo check --target x86_64-pc-windows-gnu`
where possible; macOS-only code is verified on a macOS runner. Never claim a platform was verified
if the command did not actually run on it.

## 7. Definition of done

A change is done only when: all §6 commands pass, budgets in §1 hold (measured if the change touches
runtime paths), protocol golden vectors are unchanged or the version was bumped, and the relevant
phase checklist in `ARCHITECTURE_PLAN.md` §9 is updated.
