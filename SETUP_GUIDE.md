# MeshLink — Setup & Build Guide

Zero-cloud, peer-to-peer LAN ecosystem linking **macOS (Apple Silicon)**, **Windows 11 (`x86_64`)**, **Android 14+ Phone**, and **Android 14+ Tablet**.

*(Intel macOS and Windows-on-ARM are intentionally not supported.)*

---

## 1. Prerequisites

- **Rust** (`rust-toolchain.toml` pins `1.100.0` with `rustfmt` & `clippy`):
  ```bash
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
  ```
- **Android builds**: JDK 21, Android SDK (`compileSdk 34`), Android NDK (r27+), and `cargo-ndk`:
  ```bash
  cargo install cargo-ndk
  rustup target add aarch64-linux-android x86_64-linux-android
  ```

---

## 2. Verify Core Protocol & Workspace (All Platforms)

```bash
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p meshlink-proto --test golden
```

---

## 3. Build & Run on macOS (Apple Silicon `aarch64-apple-darwin`)

```bash
cargo build --release -p meshlink-agent --target aarch64-apple-darwin
```

Run directly from terminal (prints pairing QR code immediately with `--pair` and opens the menu-bar icon):

```bash
./target/aarch64-apple-darwin/release/meshlink-agent --pair
```

Package as a minimal `.app` bundle (required by macOS for Bluetooth/Location/Notifications TCC prompts):

```bash
mkdir -p MeshLink.app/Contents/MacOS
cp desktop-agent/packaging/macos/Info.plist MeshLink.app/Contents/Info.plist
cp target/aarch64-apple-darwin/release/meshlink-agent MeshLink.app/Contents/MacOS/meshlink-agent
codesign --force --deep --sign - MeshLink.app
open MeshLink.app
```

Measure idle footprint (target ≤ 15 MB RAM, ≤ 0.5% CPU):

```bash
footprint -p meshlink-agent
top -pid $(pgrep meshlink-agent) -l 60 -stats cpu | tail -n 59
```

---

## 4. Build & Run on Windows 11 (`x86_64-pc-windows-msvc`)

Open a PowerShell terminal with the Visual Studio C++ Build Tools installed:

```powershell
rustup target add x86_64-pc-windows-msvc
cargo build --release -p meshlink-agent --target x86_64-pc-windows-msvc
.\target\x86_64-pc-windows-msvc\release\meshlink-agent.exe --pair
```

`.cargo/config.toml` enables `+crt-static` automatically, producing a single self-contained `.exe` with no VC++ redistributable needed.

Measure idle footprint:

```powershell
Get-Process meshlink-agent | Select-Object PrivateMemorySize64, WorkingSet64, CPU
```

---

## 5. Build & Install on Android 14+ (Phone & Tablet)

The same APK runs on both Phone and Tablet (`PackageManager.FEATURE_TELEPHONY` gates cellular/SMS/hotspot-host features automatically).

### 5.1 Build Rust FFI native library (`.so`)

```bash
cargo ndk -t arm64-v8a -t x86_64 \
  -o android-app/app/src/main/jniLibs \
  build --release -p meshlink-ffi
```

*(If you change `core-protocol/crates/meshlink-ffi`, regenerate Kotlin UniFFI bindings with:)*

```bash
cargo build -p meshlink-ffi --lib
cargo run -p meshlink-ffi --bin uniffi-bindgen -- generate \
  --library target/debug/libmeshlink_ffi.dylib \
  --language kotlin \
  --out-dir android-app/app/src/main/java
```

### 5.2 Build & test the Android APK

```bash
cd android-app
./gradlew assembleDebug testDebugUnitTest lintDebug
```

Install the `arm64-v8a` APK onto your Android 14+ Phone and Tablet via ADB:

```bash
adb install -r app/build/outputs/apk/debug/app-arm64-v8a-debug.apk
```

### 5.3 Silent Background Clipboard (Mode D) — every copy syncs automatically

Android 10+ only lets the focused app read the clipboard. Without any setup MeshLink still offers:
- **Quick Settings tile** ("Send Clipboard") — 1 tap after copying
- **Share sheet** ("Copy to MeshLink") — text & images
- **Screenshot observer** — new screenshots are pushed automatically (needs Photos permission)

For **fully silent capture of every copy in every app**, run the helper once per install
(USB or wireless ADB; pass the serial from `adb devices` if more than one device is listed):

```bash
# macOS / Linux
./tools/adb-helper.sh 192.168.0.114:46211            # add --with-notifications to also grant notification access

# Windows PowerShell
.\tools\adb-helper.ps1 -Serial 192.168.0.114:46211   # add -WithNotifications
```

It grants `READ_LOGS` + "Display over other apps", exempts MeshLink from battery limits, and
restarts the app. **On the device, tap "Allow" if Android asks "Allow MeshLink to access all
device logs?"** Android asks again after a reboot or app update; MeshLink then shows a
"Tap to resume silent clipboard sync" notification — tap it and press Allow.
MeshLink → **Setup** shows `Silent background clipboard: Active` when it is working.

Also set **Settings → Apps → MeshLink → Battery → Unrestricted** on Samsung devices
(the Setup tab has a button for this).

**Samsung devices:** turn off Samsung's own *Settings → Connected devices → Continue apps on
other devices → Copy and paste between devices* (or *Link to Windows* clipboard sync). It syncs
the same clipboard a second time; MeshLink ignores those echoes, but one sync system is faster
and avoids duplicate history entries.

**Clearing history:** every app has a Clear option for the shared clipboard history —
macOS/Windows tray → *Recent Shared Clipboard → Clear Clipboard History* (or *Clear history*
in the hub window); Android → Hub → *Recent Shared Clipboard → Clear*.

Measure Android `:svc` memory (target ≤ 35 MB PSS):

```bash
adb shell dumpsys meminfo dev.meshlink:svc | grep -E "TOTAL PSS|TOTAL:"
```

---

## 6. First-Time Pairing

1. Start `meshlink-agent --pair` on macOS or Windows (or click **Pair New Device (QR Code)…** in the tray menu).
2. Open **MeshLink** on your Android Phone or Tablet → **Pair** tab → **Scan QR Code**.
   For **phone ↔ tablet**: on one device tap **Show My Pairing QR (valid 120 s)**, on the other
   tap **Scan QR Code**. Pair each pair of devices once (Mac↔Phone, Mac↔Tablet, Phone↔Tablet,
   and Windows↔each); they reconnect automatically afterwards.
3. The devices authenticate with `Noise_XXpsk3_25519_AESGCM_SHA256`, persist keys in Keychain / DPAPI / Android Keystore, and auto-reconnect over LAN via mDNS (`_meshlink._tcp.local.`).
