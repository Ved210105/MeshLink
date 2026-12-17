# MeshLink — Architecture Plan

Status: **Draft v1 (pre-implementation)** · Date: 2026-11-24 · Companion: [`AGENTS.md`](AGENTS.md)

---

## 0. Executive summary

MeshLink is a 4-node, full-mesh (6 pairwise links), end-to-end encrypted LAN ecosystem with **no
server, no cloud, no account**. Three architectural decisions drive everything else:

1. **One protocol implementation, in Rust, everywhere.** `core-protocol` (framing, Noise crypto,
   session engine) is compiled natively into the desktop agent and into Android as a `.so` via UniFFI.
   Kotlin is a thin OS adapter (clipboard, telephony, BLE, Wi-Fi), never a second protocol stack.
   That eliminates the most common cross-platform bug class: two drifting wire implementations.
2. **TCP + Noise (AES-256-GCM) for v1, not QUIC.** On a LAN, QUIC's benefits (head-of-line avoidance,
   migration) are marginal while `quinn` + `rustls` add ~2–3 MB binary and several MB RAM, and duplicate
   the Noise layer. The framing is transport-agnostic so QUIC can be added in a later phase.
3. **Mobile platform limits are designed around, not fought.** Android forbids background clipboard
   reads, third-party tethering toggles and public RCS APIs. We use the sanctioned paths (Quick Settings
   tile, share target, screenshot observer, notification `RemoteInput`, Wi-Fi Direct legacy groups) and
   offer *opt-in* privileged modes (ADB helper, Shizuku) for users who want more.

```
                    ┌──────────────── Wi-Fi LAN or phone-hosted P2P group ────────────────┐
                    │                                                                      │
   ┌──────────────┐ │  Noise/TCP   ┌──────────────┐  Noise/TCP   ┌──────────────────────┐   │
   │ macOS agent  │◀┼─────────────▶│ Windows agent│◀────────────▶│ Android phone (:svc) │   │
   │ Rust, tray   │ │              │ Rust, tray   │              │ Kotlin + libmeshlink │   │
   └──────┬───────┘ │              └──────┬───────┘              └───┬──────────┬───────┘   │
          │         │                     │      Noise/TCP           │          │           │
          └─────────┼─────────────────────┴──────────────────────────┼──┐       │ BLE GATT  │
                    │                                                │  │       │ (wake /   │
                    │                              ┌─────────────────▼──▼─┐     │ hotspot)  │
                    │                              │ Android tablet (:svc)│◀────┘           │
                    │                              └──────────────────────┘                 │
                    └──────────────────────────────────────────────────────────────────────┘
   Discovery: mDNS  _meshlink._tcp.local   ·   Off-LAN: BLE GATT wake → phone starts P2P group
```

---

## 1. Monorepo structure

```
meshlink/
├── AGENTS.md
├── ARCHITECTURE_PLAN.md
├── Cargo.toml                    # [workspace] members = core-protocol/crates/*, desktop-agent
├── rust-toolchain.toml           # pinned stable; targets: aarch64/x86_64-apple-darwin,
│                                 #   x86_64/aarch64-pc-windows-msvc, aarch64/x86_64-linux-android
├── .cargo/config.toml            # crt-static on Windows, release profile tuning
│
├── core-protocol/
│   ├── crates/
│   │   ├── meshlink-proto/       # NO tokio, NO I/O. Pure types + codec. #![forbid(unsafe_code)]
│   │   │   ├── src/frame.rs      #   16-byte header, encode/decode, limits
│   │   │   ├── src/msg/          #   one module per message family (clip, notif, call, sms, hotspot, file, ctl)
│   │   │   ├── src/ids.rs        #   DeviceId (SHA-256(static pubkey)[..16]), ClipId, StreamId
│   │   │   └── tests/golden/     #   byte-exact fixtures per message type
│   │   ├── meshlink-crypto/      # snow wrapper: XXpsk3 / XX+SAS / IK, key store trait, rekey policy
│   │   ├── meshlink-engine/      # tokio current_thread: sessions, peer table, stream mux,
│   │   │                         #   chunking, backpressure, clip de-dup, discovery abstraction
│   │   └── meshlink-ffi/         # UniFFI bindings → Kotlin (callback interfaces for OS adapters)
│   ├── fuzz/                     # cargo-fuzz targets: frame decode, postcard payloads, handshake
│   └── benches/                  # transfer throughput, image pipeline
│
├── desktop-agent/
│   ├── Cargo.toml                # bin: meshlink-agent
│   ├── src/
│   │   ├── main.rs               # winit event loop on main thread; tokio rt on worker thread
│   │   ├── app.rs                # glue between engine events and UI/platform
│   │   ├── tray.rs               # tray-icon + muda menu
│   │   ├── ui/                   # egui hub window (lazy create/destroy), pairing, history, SAS dialog
│   │   ├── discovery.rs          # mdns-sd daemon
│   │   ├── ble.rs                # btleplug central: scan + GATT write for wake/hotspot
│   │   ├── imaging.rs            # PNG/JPEG passthrough, DIB→PNG, lossless WebP
│   │   └── platform/
│   │       ├── mod.rs            # traits: Clipboard, Notifier, WifiJoiner, SecretStore, Autostart
│   │       ├── macos/            # clipboard.rs (NSPasteboard), notify.rs (UNUserNotificationCenter),
│   │       │                     #   wifi.rs (CoreWLAN), keychain.rs, login_item.rs (SMAppService)
│   │       └── windows/          # clipboard.rs (Win32), toast.rs (WinRT + COM activator),
│   │                             #   wifi.rs (WlanAPI), dpapi.rs, autostart.rs (HKCU Run)
│   └── packaging/
│       ├── macos/Info.plist      # LSUIElement, NSBluetoothAlwaysUsageDescription, NSLocation…
│       ├── macos/build-app.sh    # lipo universal2 → MeshLink.app, codesign
│       └── windows/              # app.manifest (PerMonitorV2 DPI), installer (WiX/Inno), AUMID shortcut
│
├── android-app/
│   ├── settings.gradle.kts / build.gradle.kts / gradle/libs.versions.toml
│   └── app/src/main/
│       ├── AndroidManifest.xml
│       ├── jniLibs/<abi>/libmeshlink_ffi.so     # built by cargo-ndk (Gradle task `buildRustFfi`)
│       ├── res/xml/clip_paths.xml               # FileProvider paths
│       └── java/dev/meshlink/
│           ├── MeshApp.kt                       # manual DI container
│           ├── core/EngineBridge.kt             # UniFFI wrapper, lifecycle
│           ├── service/MeshService.kt           # FGS connectedDevice, process ":svc"
│           ├── service/BootReceiver.kt
│           ├── discovery/NsdDiscovery.kt        # NsdManager register + discover
│           ├── clip/ClipboardBridge.kt          # write (any time) / read (when focused)
│           ├── clip/ClipFileProvider.kt         # FileProvider subclass, authority ${appId}.clip
│           ├── clip/ClipCaptureActivity.kt      # transparent, reads clipboard on focus, finishes
│           ├── clip/ClipTileService.kt          # Quick Settings tile
│           ├── clip/ShareReceiverActivity.kt    # ACTION_SEND / SEND_MULTIPLE target
│           ├── clip/ScreenshotObserver.kt       # MediaStore ContentObserver
│           ├── clip/adb/LogcatClipWatcher.kt    # ADB helper mode (READ_LOGS)
│           ├── clip/adb/FocusOverlay.kt         # 1×1 focusable overlay (SYSTEM_ALERT_WINDOW)
│           ├── notif/MeshNotificationListener.kt
│           ├── telephony/CallMonitor.kt         # TelephonyCallback
│           ├── telephony/CallController.kt      # CallStyle actions → TelecomManager fallback
│           ├── telephony/SmsBridge.kt           # SmsManager, Telephony.Sms provider
│           ├── telephony/CallLogReader.kt
│           ├── hotspot/P2pGroupHost.kt          # WifiP2pManager.createGroup (fixed SSID/pass)
│           ├── hotspot/LocalOnlyHotspot.kt      # fallback
│           ├── hotspot/ShizukuTether.kt         # optional, real internet tethering
│           ├── ble/WakeGattServer.kt            # advertiser + GATT server
│           ├── device/RingController.kt
│           └── ui/                              # Compose: Hub, Pairing, History, Permissions wizard
│
├── docs/  protocol.md · threat-model.md · permissions.md · measurements/
└── tools/ adb-helper.sh · adb-helper.ps1 · measure-desktop.sh · measure-android.sh
```

**Release profile** (`Cargo.toml`): `opt-level=3`, `lto="fat"`, `codegen-units=1`, `panic="abort"`,
`strip=true`. Windows: `-C target-feature=+crt-static` → no VC++ redistributable. macOS: build both
`aarch64-apple-darwin` and `x86_64-apple-darwin`, `lipo` into a universal2 binary inside `MeshLink.app`.

> **"Single static binary" on macOS:** the binary is self-contained, but it ships inside a ~5-file
> `.app` bundle because `UNUserNotificationCenter`, Bluetooth (TCC) and CoreWLAN SSID access require a
> bundle identifier and `Info.plist` usage strings. There is no runtime or framework inside the bundle.

---

## 2. Networking & protocol

### 2.1 Discovery (mDNS / DNS-SD)

| Field | Value |
|---|---|
| Service type | `_meshlink._tcp.local.` |
| Instance name | random 8-char per install (not the device name — avoids leaking "Jane's MacBook") |
| Port | 47820 preferred, OS-assigned fallback |
| TXT | `v=1` (protocol), `id=<base32 DeviceId, 26 chars>`, `k=<caps bitmask>` |

- Desktop: `mdns-sd` daemon in the tokio runtime; browse + register; resolved addresses are matched
  against the paired-device table by `id`. Unknown `id`s are shown only in the pairing UI.
- Android: `NsdManager.registerService` + `discoverServices`; API 34+ `registerServiceInfoCallback`
  for address updates. Acquire no `MulticastLock` (NsdManager does not need one).
- **Fallbacks:** last-known IP:port cache per peer (tried first on wake — saves seconds); in P2P-group
  mode the phone is always `192.168.49.1` (Android GO default), delivered also via BLE.
- Peer-to-peer link election: the device with the lexicographically smaller `DeviceId` dials; the other
  only accepts. Avoids duplicate simultaneous connections.

### 2.2 Transport

- TCP, `TCP_NODELAY`, OS keepalive 30 s; application `PING` every 45 s idle (cheap, coalesced timer),
  peer considered dead after 2 missed PONGs → reconnect with exponential backoff (1 s → 60 s, jittered).
- Each Noise transport message is prefixed by a **u16 big-endian length** (Noise convention); max 65 535
  bytes including the 16-byte AES-GCM tag → max plaintext 65 519 bytes.
- **QUIC (Phase 4+, optional):** same inner frames carried over `quinn` streams with Noise-derived
  keys; only if measurements show a need (e.g. many parallel transfers on lossy P2P links).

### 2.3 Inner frame (frozen, little-endian, 16-byte header)

```
 0        1        2                4                8                12               16
 ┌────────┬────────┬────────────────┬────────────────┬────────────────┬────────────────┬──────────
 │ ver u8 │ type u8│   flags u16    │  stream  u32   │    seq  u32    │ payload_len u32│ payload…
 └────────┴────────┴────────────────┴────────────────┴────────────────┴────────────────┴──────────
 flags: bit0 MORE (chunk continues) · bit1 ACK_REQ · bit2 OPTIONAL · bit3 ZSTD (payload zstd-compressed)
        bit4 FIN (stream end) · bit5 CANCEL · bits 6–15 reserved (must be 0)
 stream: 0 = control stream; odd = opened by dialer, even = opened by listener
```

Payloads are `postcard`-encoded Rust structs. Blob streams (`CLIP_DATA`, `FILE_DATA`) carry raw bytes
with no postcard wrapper. Flow control: per-stream credit window (default 1 MiB, granted via `ACK`),
so a 200 MB file never starves clipboard or call alerts — **control & call frames always preempt blob
chunks** in the send scheduler (two-level priority queue).

### 2.4 Message catalogue (v1)

| Type | Name | Dir | Purpose |
|---|---|---|---|
| 0x01 | `HELLO` | ↔ | proto version, DeviceId, name, platform, caps bitmask, battery |
| 0x02/03 | `PING`/`PONG` | ↔ | liveness |
| 0x04 | `ACK` | ↔ | seq ack + stream credit |
| 0x05 | `ERROR` | ↔ | code + optional message |
| 0x10 | `CLIP_OFFER` | → | `ClipId`(u128), origin, lamport ts, kind (text/image/files), mime, size, sha256, 128 px thumbnail (≤ 8 KB WebP) |
| 0x11 | `CLIP_DATA` | → | blob stream for the clip |
| 0x12 | `CLIP_PULL` | ← | lazy fetch of a large clip / history item |
| 0x13 | `HISTORY_REQ`/`RESP` (0x14) | ↔ | list of recent `CLIP_OFFER` metadata |
| 0x20 | `NOTIF_POST` | phone→ | key, app, title, text, actions[] (incl. RemoteInput reply capability), icon hash |
| 0x21 | `NOTIF_REMOVED` | ↔ | dismiss sync |
| 0x22 | `NOTIF_ACTION` | →phone | key, action index, optional reply text |
| 0x30 | `CALL_STATE` | phone→ | ringing / offhook / idle, number, contact name, photo hash |
| 0x31 | `CALL_CMD` | →phone | answer / decline / silence / decline-and-SMS(text) |
| 0x32/33 | `CALLLOG_REQ`/`RESP` | ↔ | paged call log |
| 0x40/41 | `SMS_THREADS_REQ`/`RESP` | ↔ | conversation list (paged) |
| 0x42/43 | `SMS_MSGS_REQ`/`RESP` | ↔ | messages of a thread |
| 0x44 | `SMS_SEND` | →phone | thread/address, body, sim slot; result via `ACK`/`ERROR` |
| 0x50 | `HOTSPOT_CMD` | →phone | start/stop, mode (p2p / lohs / tether) |
| 0x51 | `HOTSPOT_INFO` | phone→ | SSID, passphrase, band, GO IP, mode, expiry |
| 0x60–63 | `FILE_OFFER`/`ACCEPT`/`DATA`/`DONE` | ↔ | name, size, sha256, resume offset |
| 0x70 | `RING` | ↔ | find-my-device (start/stop) |
| 0x71 | `ACTION` | ↔ | generic hub action (lock screen, open URL locally, media key) — `OPTIONAL` |
| 0x72 | `STATUS` | ↔ | battery, charging, network, signal — `OPTIONAL` |

### 2.5 Security & pairing

**Identity:** each install generates a static X25519 key pair. `DeviceId = SHA-256(pubkey)[0..16]`.
Private keys live in macOS Keychain, Windows DPAPI (`CryptProtectData`, user scope), or on Android in a
file encrypted by an AES-256-GCM key held in Android Keystore (Keystore cannot export raw X25519 for snow).

**Pairing via QR (any device with a screen ↔ Android camera):**
1. Initiator displays QR: `meshlink://pair?v=1&id=<DeviceId>&pk=<static pubkey b64url>&psk=<32 random bytes b64url>&a=<ip:port,…>&exp=<unix ts, +120 s>`.
2. Android scans (Google Code Scanner — no camera permission, on-device), connects to `a`.
3. Handshake `Noise_XXpsk3_25519_AESGCM_SHA256` with the one-time PSK; scanner additionally verifies
   the responder's static key equals `pk` from the QR. MITM is impossible without seeing the QR.
4. Both persist `{DeviceId, pubkey, name, platform}`; PSK is discarded.

**Pairing without a camera (Mac ↔ Windows):** `Noise_XX_25519_AESGCM_SHA256`, then both screens show a
6-digit SAS = `u32(BLAKE2s(handshake_hash)[0..4]) mod 10^6`; user confirms both match. (A short code is
deliberately *not* used as a PSK — a 6-digit PSK is offline-brute-forceable by an active MITM.)

**Mesh introduction (Phase 4):** once a new device pairs with one member, that member can, with user
confirmation, send a signed roster entry to the others, so pairing 4 devices needs 3 pairings, not 6.

**Reconnect:** `Noise_IK_25519_AESGCM_SHA256` (initiator already knows responder static key) — 1 RTT.
**Rekey:** `snow` `rekey_outgoing/incoming` every 1 h or 2^20 messages. Unpaired static keys are rejected
after the first handshake message. **Revocation:** "Forget device" deletes the key; peers reject it.

---

## 3. Universal clipboard (text + images)

### 3.1 Common pipeline

```
 local change ─▶ privacy filter ─▶ normalize ─▶ dedupe (sha256 + ClipId) ─▶ size policy ─▶ CLIP_OFFER + CLIP_DATA to all peers
 remote CLIP  ─▶ verify sha256 ─▶ write to OS clipboard with echo-guard token ─▶ add to history ring
```

- **Loop prevention:** every write remembers `(sha256, ClipId)`; the next local-change event whose hash
  matches is swallowed. Lamport timestamp resolves "two devices copied at the same moment" (last-writer wins).
- **Eager vs lazy:** text and images ≤ 8 MB (post-compression) are pushed eagerly to all peers so paste is
  instant. Larger items send only `CLIP_OFFER` (with thumbnail) and are pulled on demand (Phase 4: true
  delayed rendering — Windows `SetClipboardData(fmt, NULL)` + `WM_RENDERFORMAT`, macOS
  `NSPasteboardItemDataProvider`, Android `ContentProvider.openFile` returning a pipe streamed from the network).
- **History:** last 25 items metadata + thumbnails in RAM (~250 KB); full blobs spilled to an app cache
  directory, encrypted with a per-install key, LRU-capped at 200 MB.

### 3.2 Image size policy ("smart compression")

Screenshots are passed through **as their original encoded bytes** whenever possible. Compression is
decided by expected time, not just size:

```
if size ≤ 5 MB                               → send as-is (PNG/JPEG passthrough)
elif est_link_time(size) < 300 ms            → send as-is (fast 5 GHz LAN: 5–10 MB ≈ 100–200 ms)
else                                         → lossless WebP (image-webp), typically 25–40 % smaller than PNG for UI content
     if still > 15 MB and link slow          → offer lossy WebP q≈92 as a user-visible "compressed" variant + lazy original
```

`est_link_time` uses an EWMA of measured per-peer throughput (updated on every blob transfer). This matters
because P2P-group / 2.4 GHz links can be 20–60 Mbps, where an 8 MB PNG takes over a second.
Receivers that need a different format (Windows clipboard has no WebP format) transcode on arrival:
WebP→PNG + `CF_DIBV5`. Decoding a 5K screenshot needs ~59 MB of raster transiently — this is the documented
transient budget in AGENTS.md §1; the raster is dropped immediately and the allocator returns memory
(macOS `malloc_zone_pressure_relief`, Windows `HeapCompact`/`SetProcessWorkingSetSize(-1,-1)` after large ops).

### 3.3 macOS — `NSPasteboard` (objc2-app-kit)

- **Detecting changes:** macOS has no clipboard-change notification. Poll `NSPasteboard.generalPasteboard.changeCount`
  with a `DispatchSource` timer at 500 ms with 250 ms leeway (coalesced by the OS → negligible CPU). Back off to
  1 s when `CGEventSourceSecondsSinceLastEventType` > 60 s (user idle).
- **Reading:** check types in order: `org.nspasteboard.ConcealedType`/`TransientType`/`AutoGeneratedType` →
  skip. Then `public.png` (raw bytes, passthrough) → `public.jpeg` → `public.tiff` (system screenshot
  `⌘⌃⇧4` provides PNG+TIFF; TIFF-only sources are converted to PNG via `NSBitmapImageRep representationUsingType:NSBitmapImageFileTypePNG`)
  → `public.file-url` (copied image files: read file if image ≤ limit) → `public.utf8-plain-text`.
- **Writing:** `clearContents`, then on one `NSPasteboardItem` set `public.png` data **and** `public.tiff`
  (for older apps like Preview-paste-into-Keynote paths), plus `org.meshlink.origin` marker type. Record the
  returned `changeCount` as the echo-guard.
- Apple Universal Clipboard (Handoff) coexists. We deliberately do **not** tag our writes with
  `org.nspasteboard.AutoGeneratedType`: that would make other clipboard managers ignore real user content.
  The private `org.meshlink.origin` type is our only marker.

### 3.4 Windows 11 — Win32 clipboard (windows crate)

- **Detecting changes:** message-only window (`HWND_MESSAGE`) + `AddClipboardFormatListener` →
  `WM_CLIPBOARDUPDATE`. Fully event-driven, zero polling. Debounce 50 ms (apps often set several formats).
- **Privacy:** skip if `ExcludeClipboardContentFromMonitorProcessing` is present, or if
  `CanIncludeInClipboardHistory`/`CanUploadToCloudClipboard` = 0 (password managers set these).
- **Reading images, in priority order:**
  1. Registered format `"PNG"` (`RegisterClipboardFormatW(L"PNG")`) — provided by Snipping Tool, Chrome,
     Office, Paint. Raw PNG bytes → passthrough.
  2. `CF_DIBV5` → BMP header + pixels → encode PNG. Handle `BI_BITFIELDS` masks, top-down vs bottom-up
     (negative `biHeight`), 32-bpp alpha validity (if every alpha byte is 0, treat as opaque — common bug).
  3. `CF_DIB` (24/32 bpp) same converter.
  4. `CF_HDROP` → single image file ≤ limit → read bytes.
  5. `CF_UNICODETEXT` for text.
- **Writing images:** `OpenClipboard(hwnd)` with retry (another app may hold it: 10 × 20 ms), `EmptyClipboard`,
  `SetClipboardData("PNG", hglobal_png)` **and** `SetClipboardData(CF_DIBV5, hglobal_dib)` (Windows synthesizes
  `CF_DIB`/`CF_BITMAP`), plus private format `"MeshLink.Origin"` for echo suppression. To keep incoming remote
  clips out of Windows' own cloud clipboard, also set `CanUploadToCloudClipboard = 0`.
- **Text:** `arboard` is fine; images bypass arboard because arboard decodes to RGBA (memory) and loses PNG passthrough.

### 3.5 Android — receiving (PC → Android), works in background

Writing to the clipboard is permitted from a foreground service.

```kotlin
// 1. persist bytes: cacheDir/clip/<sha256>.png (keep last 10, delete older — URIs must stay valid while on clipboard)
// 2. URI via FileProvider subclass (authority "${applicationId}.clip", res/xml/clip_paths.xml → <cache-path name="clip" path="clip/"/>)
val uri = FileProvider.getUriForFile(ctx, "${ctx.packageName}.clip", file)
val clip = ClipData.newUri(ctx.contentResolver, "MeshLink image", uri)   // resolver supplies "image/png" via getType()
clip.description.extras = PersistableBundle().apply {
    putBoolean(ClipDescription.EXTRA_IS_REMOTE_DEVICE, true)           // API 33+: suppress the "copied" preview overlay
}
clipboardManager.setPrimaryClip(clip)
```

- `ClipboardService` grants the pasting app temporary read permission on `content://` URIs in the primary
  clip (the URI must be owned by our uid and the provider must have `android:grantUriPermissions="true"`,
  `exported="false"`). Samsung Notes, Keyboard image paste, Gmail, WhatsApp accept `image/png` clip URIs.
- Text: `ClipData.newPlainText`; sensitive text sets `ClipDescription.EXTRA_IS_SENSITIVE`.
- Samsung One UI's clipboard history (Samsung Keyboard) picks the item up automatically.

### 3.6 Android — sending (Android → PC): the background-read problem

Since Android 10 only the focused app or default IME may read the clipboard. MeshLink offers four
paths, all usable together:

| Mode | Setup | How it works | UX |
|---|---|---|---|
| **A. Quick Settings tile** (default, zero ADB) | add tile once | `ClipTileService.onClick` → `startActivityAndCollapse(PendingIntent)` (API 34+ signature) to `ClipCaptureActivity` (translucent, `noHistory`, `excludeFromRecents`), which reads `getPrimaryClip()` in `onWindowFocusChanged(true)` and finishes in < 100 ms | 1 tap after copying |
| **B. Share target** | none | `ShareReceiverActivity` handles `ACTION_SEND`/`SEND_MULTIPLE` `text/*`, `image/*`; One UI screenshot toolbar → Share → MeshLink | natural for screenshots |
| **C. Screenshot observer** | `READ_MEDIA_IMAGES` (or API 34 partial "selected photos" — then disabled) | `ContentObserver` on `MediaStore.Images` filtered to `RELATIVE_PATH` `DCIM/Screenshots/` or `Pictures/Screenshots/`, item < 10 s old → auto-push to desktop clipboards | fully automatic for screenshots |
| **D. ADB helper** (opt-in, power users) | `tools/adb-helper.sh` once | see below | fully automatic for all copies |

**ADB helper mode details**

```bash
adb shell pm grant dev.meshlink android.permission.READ_LOGS
adb shell appops set dev.meshlink SYSTEM_ALERT_WINDOW allow
```

1. `LogcatClipWatcher` runs `logcat -T 1 -v brief ClipboardService:E *:S` as a long-lived child process
   from `:svc` (one process, blocking read → no polling).
2. `:svc` keeps an `OnPrimaryClipChangedListener` registered. When another app copies, `ClipboardService`
   skips notifying us (we are in the background) and logs `Denying clipboard access to <our pkg>…`.
   That log line is our "clipboard changed" signal. (Exact log text and tag differ between AOSP versions
   and One UI builds. The matcher is a configurable regex covered by a test.)
3. `FocusOverlay` adds a 1×1 px `TYPE_APPLICATION_OVERLAY` window **without** `FLAG_NOT_FOCUSABLE`; on
   `onWindowFocusChanged(true)` it reads the clip and removes itself (~30–60 ms, invisible).
4. **Risks to verify on One UI 7/8 (Android 15/16):** Android 13+ shows a "Allow access to all device logs?"
   consent dialog on log access — keep the logcat process long-lived so consent is needed at most once per
   service start; overlay focus-stealing may interrupt IME in rare cases — rate-limit to 1 read / 500 ms.
   Grants survive reboot but not reinstall. Mode D auto-disables itself if either grant is revoked.

**Optional future (Shizuku):** with Shizuku running, privileged calls (tethering, see §5.4) run under the shell uid
without per-boot ADB; clipboard reading still uses the overlay path.

---

## 4. Calls & SMS/Messages bridge (phone → Mac / Windows / Tablet)

The tablet runs the same APK; `PackageManager.FEATURE_TELEPHONY` absent ⇒ it acts as a *client* (shows
alerts, sends commands), exactly like the desktops.

### 4.1 Incoming call alerts

- **Detection:** `TelephonyManager.registerTelephonyCallback(executor, CallStateListener)` (API 31+;
  `PhoneStateListener` on API 29–30). Needs `READ_PHONE_STATE`; the caller number requires `READ_CALL_LOG`.
  Contact name/photo via `ContactsContract.PhoneLookup` (`READ_CONTACTS`). Photo sent once, cached by hash.
- **Latency target:** ring → desktop toast < 300 ms (CALL_STATE is top-priority in the send scheduler).

### 4.2 Answer / decline from another device

Primary path (no special permissions beyond the listener): the dialer's ongoing-call notification uses
`Notification.CallStyle` (API 31+, Samsung Phone app included) with answer/decline `PendingIntent`s.
`MeshNotificationListener` keeps a reference to the active call notification and `send()`s the chosen action.

Fallback: `TelecomManager.acceptRingingCall()` / `endCall()` with `ANSWER_PHONE_CALLS` (deprecated since API 29
but functional through Android 16; isolated behind an interface so removal is a one-file change).

"Decline + SMS": decline, then `SmsManager.sendTextMessage` (canned replies configurable).
**Call audio never crosses the LAN** (Android reserves `CAPTURE_AUDIO_OUTPUT` for system apps). On macOS
and Windows the agent acts as a Bluetooth HFP hands-free unit for the phone, but only on the computer where the user
answers or dials (never on ring); the phone reports Bluetooth/route state (`CALL_AUDIO`) and holds off its auto-speaker
while a computer is bringing the link up, with fast fallback to the phone speaker. The tablet keeps audio on the phone. Feasibility and verification status: [`docs/call-audio-hfp.md`](docs/call-audio-hfp.md).

### 4.3 Notifications & messages (SMS, RCS, chat apps)

- `NotificationListenerService` (user enables in Settings → Notification access; wizard deep-links
  `ACTION_NOTIFICATION_LISTENER_SETTINGS`). Forward `NOTIF_POST` for user-selected apps; images in
  `MessagingStyle` are forwarded as thumbnails.
- **Reply:** if the notification has an action with `RemoteInput`, we fill `RemoteInput.addResultsToIntent`
  with the text and `send()` it. This is the **only** viable path for RCS (no public RCS API exists) and works for
  Google Messages, Samsung Messages, WhatsApp, Signal, Telegram.
- **SMS history & compose:** read `Telephony.Sms`/`Telephony.Mms` providers (`READ_SMS`); send via
  `SmsManager` (`SEND_SMS`, `getSmsManagerForSubscriptionId` for dual-SIM). Sent SMS are written to the provider
  by the system only for the default SMS app; MeshLink does not become the default SMS app, so desktop-sent SMS
  appear in the thread via the system's sent-box behavior on Samsung (to verify), otherwise we show them locally.
- **Call log:** `CallLog.Calls` (`READ_CALL_LOG`), paged 50 rows per response.
- **Dismiss sync:** dismissing on any device sends `NOTIF_REMOVED`; the phone calls `cancelNotification(key)`.

### 4.4 Desktop presentation

- **macOS:** `UNUserNotificationCenter` with categories: `CALL` (Answer, Decline, Reply-with-SMS
  `UNTextInputNotificationAction`) and `MSG` (Reply text input, Mark read). Calls use
  `interruptionLevel = .timeSensitive` (entitlement-free for local notifications when the user allows it).
- **Windows:** WinRT `ToastNotificationManager` with XML `<toast scenario="incomingCall">` (stays on screen,
  rings), buttons + `<input type="text">`. Unpackaged apps need: an AUMID on a Start-menu shortcut
  (`System.AppUserModel.ID` + `ToastActivatorCLSID`) and a COM `INotificationActivationCallback` server registered
  under HKCU, implemented with the `windows` crate — so actions work even after toasts move to Action Center.
- **Tablet:** heads-up notification with `CallStyle.forIncomingCall` + full-screen intent
  (`USE_FULL_SCREEN_INTENT`; Android 14+ requires user grant for non-calling apps → wizard step).

### 4.5 Distribution & permission policy

`READ_SMS`, `SEND_SMS`, `READ_CALL_LOG` are Google Play "restricted permissions" (default handler or approved
exception). Plan: **two flavors** — `full` (sideload / GitHub releases / Galaxy Store review) with SMS & call-log
features, `play` with notification-listener-based messaging only. Feature code is flavor-gated, not forked.

---

## 5. Remote hotspot & BLE wake

### 5.1 What Android actually allows

| Mechanism | Third-party app? | Internet for clients? | Fixed SSID/pass? | Notes |
|---|---|---|---|---|
| Real tethering hotspot (`TetheringManager.startTethering`) | ❌ system/privileged only | ✅ | ✅ | via Shizuku/ADB shell only |
| `WifiManager.startLocalOnlyHotspot` | ✅ | ❌ | ❌ random each time | needs `NEARBY_WIFI_DEVICES` (33+) |
| **Wi-Fi Direct group** (`WifiP2pManager.createGroup` + `WifiP2pConfig.Builder`) | ✅ | ❌ | ✅ (API 29+: `setNetworkName("DIRECT-ml-…")`, `setPassphrase`) | legacy clients (Mac/Windows) join it as a normal WPA2 AP |

**Decision:** default = **Wi-Fi Direct group with deterministic credentials** (derived from the mesh secret, so
desktops can store the Wi-Fi profile once and auto-join without any message exchange). Band: `setGroupOperatingBand(GROUP_OWNER_BAND_5GHZ)` with 2.4 GHz fallback. LocalOnlyHotspot is the fallback for devices whose
P2P stack misbehaves. **Shizuku mode** (opt-in) runs `TetheringManager.startTethering(TETHERING_WIFI)` under
the shell uid to give clients real cellular internet.

> Router-less P2P mode gives the 4 devices a private link (clipboard, files, messages) but **no internet**
> unless Shizuku/tether mode is used. This is surfaced plainly in the UI.

### 5.2 BLE wake design (phone is GATT **peripheral**, other devices are **centrals**)

Rationale: macOS `CBPeripheralManager` cannot advertise manufacturer/service data, and Windows advertising
support is inconsistent — but **every** platform is a reliable BLE *central*, and `btleplug` covers central on
macOS + Windows. The phone, already running an FGS, advertises cheaply.

- **Phone advertiser:** `BluetoothLeAdvertiser`, `ADVERTISE_MODE_LOW_POWER`, `TX_POWER_MEDIUM`, connectable,
  service UUID `MESHLINK_WAKE` (fixed 128-bit) + 8-byte service data `HMAC-SHA256(mesh_key, floor(t/600))[0..8]`
  (rotating, so the phone is not trivially trackable and non-members can't recognise it).
  Advertising is enabled **only when the phone has no MeshLink peers connected** (i.e., off-LAN) — zero cost otherwise.
- **GATT service `MESHLINK_WAKE`:**
  - `CMD` (write-with-response): `nonce(16) | cmd(u8) | DeviceId(16) | HMAC-SHA256(pair_key_with_that_device, nonce‖cmd‖DeviceId‖t)[0..16]`
  - `RESP` (notify): AES-256-GCM-encrypted `HOTSPOT_INFO` (SSID, pass, GO IP, port) under the pairwise key.
  - Replay protection: phone tracks nonces for 10 min and rejects |t − now| > 60 s.

### 5.3 End-to-end flow (MacBook off-LAN, wants the mesh)

```
 Mac (central, btleplug)                 Phone (:svc, GATT server)                Windows / Tablet
 ─────────────────────────────────────────────────────────────────────────────────────────────────
 user clicks "Connect via phone" ──▶ scan MESHLINK_WAKE, match rotating tag (≤ 2 s)
 connect GATT, write CMD(start_p2p) ─────▶ verify HMAC, nonce, time
                                          WifiP2pManager.createGroup(config)  (≈ 1–3 s)
                     ◀──── notify RESP {SSID DIRECT-ml-xxxx, pass, 192.168.49.1:47820}
 disconnect BLE
 join Wi-Fi: CoreWLAN associateToNetwork ──────────────────────────────▶ (Windows/Tablet either do the same
 Noise IK to 192.168.49.1:47820 ─────────▶ session up; mDNS also works on group      BLE dance, or auto-join the
                                                                                     stored profile on seeing SSID)
 total target: ≤ 8 s from click to clipboard-ready
```

Group teardown: phone stops the group after 10 min with no peers, or on `HOTSPOT_CMD(stop)`.

### 5.4 Platform Wi-Fi join

- **macOS:** `CWWiFiClient.sharedWiFiClient().interface()` → `scanForNetworksWithName:` →
  `associateToNetwork:password:error:`. SSID visibility requires Location Services authorization
  (`CLLocationManager.requestWhenInUseAuthorization`, `NSLocationUsageDescription`) on macOS 14+. Save to keychain-backed known networks for future auto-join.
- **Windows:** `WlanOpenHandle` → `WlanSetProfile` with a WPA2-PSK XML profile (`connectionMode=auto`, so Windows
  reconnects by itself next time) → `WlanConnect`. Location permission is required for scan results on Win11
  24H2+; request via `Windows.Devices.Geolocation` consent or instruct user once.
- **Tablet:** `WifiNetworkSpecifier` + `ConnectivityManager.requestNetwork` (app-scoped, no internet expected —
  matches P2P mode) or `WifiManager.addNetworkSuggestions` for auto-join.
- **Phone side (Android 13+):** `NEARBY_WIFI_DEVICES` (`neverForLocation`), `ACCESS_WIFI_STATE`, `CHANGE_WIFI_STATE`;
  Bluetooth: `BLUETOOTH_ADVERTISE`, `BLUETOOTH_CONNECT`. P2P group creation from a `connectedDevice` FGS must be
  verified on One UI 7/8 (Risk R4).

---

## 6. Cross-device control hub

**Desktop:** tray icon (template image on macOS, light/dark icons on Windows). Menu: peers with battery/status,
"Send clipboard to…", "Send file…", "Ring…", "Connect via phone hotspot", "Clipboard history…", "Open hub", "Pair new device", "Quit".
**Hub window (egui):** created on demand from the same `winit` event loop as the tray (egui-winit + egui_glow,
not eframe), destroyed on close so GL context + font atlas memory (~8–10 MB) returns to the OS. Tabs: Devices,
History (thumbnails), Messages, Calls, Files.
**Android:** Compose hub in the UI process + persistent FGS notification with actions (Send clipboard, Ring tablet)
+ QS tile + share target.

| Action | Mechanism |
|---|---|
| Send file / screenshot | `FILE_OFFER` → receiver auto-accepts from paired devices ≤ 1 GB (configurable); desktop saves to `~/Downloads/MeshLink`, Android via `MediaStore.Downloads` |
| Ring / find | Android: `MediaPlayer` on `USAGE_ALARM` at max alarm volume + flashlight via `CameraManager.setTorchMode`; desktop: system sound loop + window flash |
| Clipboard history | `HISTORY_REQ` to a peer, pull with `CLIP_PULL` |
| Status | `STATUS` every 5 min or on change (battery ±5 %, charging, network) |

---

## 7. Android background-execution strategy (14 / 15 / 16)

- **One FGS:** `MeshService`, `android:process=":svc"`, `foregroundServiceType="connectedDevice"`,
  permission `FOREGROUND_SERVICE_CONNECTED_DEVICE` plus its prerequisite (`CHANGE_NETWORK_STATE` /
  `BLUETOOTH_CONNECT`). Never `dataSync` (Android 15's 6-hour daily cap) and never `phoneCall`.
- **Start paths:** user opens app; `BOOT_COMPLETED` (connectedDevice is still allowed from boot on Android 15);
  `MY_PACKAGE_REPLACED`; BLE `PendingIntent` scan result. Android 15 forbids starting some FGS types from
  `BOOT_COMPLETED` — connectedDevice is not among them, but this is re-verified each new OS release.
- **Memory:** `:svc` loads only `libmeshlink_ffi.so` + Android framework; no Compose, no AppCompat, no image libs
  (thumbnails are produced in Rust). Expected PSS 22–30 MB.
- **Samsung:** permissions wizard asks for "Unrestricted" battery (`ACTION_REQUEST_IGNORE_BATTERY_OPTIMIZATIONS`) and
  links to *Settings → Battery → Background usage limits → Never sleeping apps*.
- **Forward-looking:** Android's **local network access protection** (opt-in on 16, expected to be enforced with a
  future targetSdk) will gate LAN sockets behind a runtime permission (`ACCESS_LOCAL_NETWORK`, NEARBY_DEVICES group).
  The permission wizard is designed to add it without UI rework.
- **Doze:** the TCP connection may be frozen during deep Doze; on wake, IK reconnect is ~1 RTT. Incoming
  calls/notifications wake the CPU anyway, so phone→PC alerts are unaffected.

---

## 8. Threat model (summary — full version in `docs/threat-model.md`)

| Threat | Mitigation |
|---|---|
| Rogue device on same Wi-Fi | Only paired static keys accepted (IK/XX with key pinning) |
| MITM during pairing | QR carries pubkey + 256-bit PSK; camera-less uses SAS comparison |
| Passive sniffing | All payloads Noise AES-256-GCM; mDNS/BLE carry no user data |
| BLE replay / tracking | Rotating HMAC tag; nonce + timestamp + per-pair HMAC on commands |
| Stolen laptop | Keys in Keychain/DPAPI; "Forget device" from any other node revokes it mesh-wide (Phase 4) |
| Malicious peer sends huge/malformed frames | Decode-time limits, credit-based flow control, fuzzing |
| Password managers' secrets leaking | Clipboard privacy markers honored on all platforms |

---

## 9. Implementation roadmap (4 phases, each independently verifiable)

### Phase 1 — Secure core + desktop text clipboard (Mac ↔ Windows)

**Build**
- Cargo workspace, `rust-toolchain.toml`, CI (Linux: check/test/clippy/fmt; macOS + Windows runners: build + platform tests).
- `meshlink-proto`: header, all v1 message structs (even ones used later), limits, golden fixtures, fuzz target.
- `meshlink-crypto`: XXpsk3 / XX+SAS / IK, rekey, `SecretStore` trait + Keychain/DPAPI impls.
- `meshlink-engine`: peer table, dial election, sessions, stream mux, priority scheduler, reconnect, clip dedupe.
- `desktop-agent`: tray, mdns-sd, text clipboard (arboard + change detection per §3.3/§3.4), SAS pairing window, autostart.

**Exit criteria**
- [x] `cargo test --workspace` green incl. golden + handshake tests (wrong key, replay, truncated frames) — verified on `aarch64-apple-darwin` (51 tests passing, `clippy -D warnings` & `fmt --check` green).
- [ ] 1 h fuzzing of frame decode with no crash.
- [ ] Mac ↔ Windows text clip end-to-end p95 < 150 ms on the same 5 GHz LAN.
- [ ] Idle RAM ≤ 15 MB, idle CPU ≤ 0.5 % on both OSes (measurements committed to `docs/measurements/phase1.md`). *(2026-11-24, macOS only: 9.4 MB / 0.23 % idle with 1 peer, down from 17 MB, via space-efficient libmalloc settings + no cached pasteboard image copies — `docs/measurements/2026-11-24-idle-footprint.md`. Windows not measured yet; images written to the clipboard (TIFF) and image history still cost RAM, see open items there.)*
- [ ] Kill/restart either agent → automatic reconnect < 3 s. *(2026-11-24: reconnect scheduler (1 s → 60 s backoff, both sides dial, duplicate links resolved) + restart regression test `restarted_peer_reconnects_and_its_clips_are_accepted`; real Mac restart reconnected to the tablet on its own — exact latency not yet timed.)*

### Phase 2 — Android node + image clipboard on all 4 devices

**Build**
- `meshlink-ffi` (UniFFI) + Gradle `buildRustFfi` task (cargo-ndk, arm64-v8a + x86_64 for emulator).
- `MeshService` (`:svc`), NsdDiscovery, QR pairing (desktop shows QR in egui; phone/tablet scan), tablet↔phone QR pairing.
- Image pipeline: macOS PNG/TIFF, Windows PNG/`CF_DIBV5`, smart compression, Android FileProvider writes.
- Android → PC: QS tile, share target, screenshot observer, ADB helper mode + `tools/adb-helper.{sh,ps1}`.
- Compose UI: pairing, device list, permission wizard.

**Exit criteria**
- [x] `./gradlew assembleDebug testDebugUnitTest lintDebug` green.
- [ ] Matrix test (all 12 directed pairs): text and a 4K screenshot copy→paste works; Mac `⌘⇧⌃4` → paste into Samsung Notes on tablet < 1 s on 5 GHz.
- [ ] Windows Snipping Tool → Android paste; Android screenshot → Windows Paint paste.
- [ ] 12 MB PNG triggers WebP path on a throttled link (tc/netem or 2.4 GHz) and arrives < 2 s.
- [ ] `:svc` PSS ≤ 35 MB idle with 3 peers; survives 8 h overnight Doze test on One UI with reconnect on unlock.
- [ ] Password copied from Bitwarden/1Password is **not** synced (privacy markers).
- [x] Android → desktop copies sync silently in the background (Mode D) on One UI 8 / Android 16 — verified Tab S9 FE → Mac, see `docs/measurements/2026-11-24-sync-fix.md`. `:svc` PSS 24 MB with 1 peer.

### Phase 3 — Calls, SMS & notifications bridge

**Build**
- CallMonitor, CallController (CallStyle → TelecomManager fallback), SmsBridge, CallLogReader, NotificationListener with RemoteInput reply.
- macOS UN categories, Windows toast COM activator + AUMID shortcut, tablet CallStyle full-screen notification.
- Hub tabs: Messages (threads, compose), Calls (log, quick actions). Flavors `full` / `play`.

**Exit criteria**
- [ ] Incoming call → toast on Mac, Windows, tablet in < 300 ms p95; Answer/Decline from each works on Samsung Phone app.
- [ ] Decline-with-SMS delivered; RCS reply from Windows toast arrives in Google/Samsung Messages thread.
- [ ] Dismissing a notification on any device removes it everywhere within 1 s.
- [ ] Phone numbers and message bodies absent from all logs (grep test in CI on captured logs).
- [ ] Budgets from Phase 1/2 still hold.
- [ ] Call audio on Mac & Windows via Bluetooth HFP + automatic LAN Phone Speakerphone fallback:
      outgoing-dial race fixed in `HandsFreeBridge` (`lan_offhook` / `CallSetup`), wideband mSBC
      `CodecNegotiation` enabled on macOS `IOBluetoothHandsFreeDevice`, WinRT `PhoneLineTransportDevice`
      backend added on Windows 11, and remote `SpeakerOn`/`SpeakerOff`/`MuteOn`/`MuteOff` (`CallAction`
      6..9, `open_enum!`, golden vectors unchanged) + outgoing call ownership/hangup & auto-speakerphone
      implemented on Android (`CallController.kt`, `CallMonitor.kt`, `MeshService.kt`) — see
      `docs/call-audio-hfp.md` (live cellular SCO call still requires user hardware test).
- [x] Call-audio architecture v2 (2026-11-29): intent-only Bluetooth connect, phone-reported
      `CALL_AUDIO` state (`0x37`, OPTIONAL; new golden fixture, others unchanged), `PreferBluetooth` /
      `BluetoothOn` actions, connect timeout + duplicate-entry retry + SCO retries, local diag log.
- [ ] Verify on hardware that End disconnects a call answered from the Mac. Android uses Telecom
      for active hang-up and the Mac keeps the call controls available until the phone reports idle.

### Phase 4 — Hotspot, BLE wake, control hub & hardening

**Build**
- WakeGattServer + rotating advertiser; desktop `btleplug` central; P2pGroupHost with derived credentials; LOHS fallback; Shizuku tether mode.
- macOS CoreWLAN / Windows WlanAPI / tablet `WifiNetworkSpecifier` join; stored profiles for auto-join.
- Hub: files (resume, SHA-256 verify), ring/find, clipboard history UI, status; mesh introduction & mesh-wide revocation.
- Delayed-rendering clipboard for large items; optional QUIC evaluation (keep only if measurably better).
- Packaging: signed/notarized `MeshLink.app` (universal2), Windows installer (+ arm64 optional), release APKs per ABI.

**Exit criteria**
- [ ] With router off: click "Connect via phone" on Mac → clipboard working in ≤ 8 s; Windows + tablet join the same group.
- [ ] BLE replay of a captured CMD write is rejected; non-paired central cannot obtain HOTSPOT_INFO.
- [ ] Phone BLE advertising is off while on-LAN with peers (verified via `dumpsys bluetooth_manager`).
- [ ] 1 GB file transfer survives Wi-Fi drop and resumes; hash verified.
- [ ] Final budget audit: desktop ≤ 15 MB / ≤ 0.5 % CPU, `:svc` ≤ 35 MB, binary ≤ 8 MB, APK ≤ 10 MB per ABI.
- [x] Phone SMS inbox on the desktop: `SMS_THREADS_*` / `SMS_MSGS_*` (already in the protocol, no wire change) are now
  served by Android (`SmsHistory.kt`, `READ_SMS`, Full build only; SMS only, no MMS) and shown in the Hub's Messages page
  with in-thread replies. History is held only while the Hub window is open.
  *(2026-11-27: verified on Mac with S23 Ultra — 184 conversations, thread view, Gujarati text.)*
- [x] Hub UI redesign on the shared "Liquid Glass" design system (`docs/design-system.md`): desktop egui Hub
  (unified Liquid Glass palette, colored System Settings icon wells, top-lit controls, pill switches, and behind-window
  glass sidebar via macOS `NSVisualEffectView` blur and Windows 11 DWM Acrylic/Mica `DWMWA_SYSTEMBACKDROP_TYPE` with
  graceful opaque fallback) and Android phone/tablet adaptive 3-tier Compose UI (`MainActivity.kt`, `MeshTheme.kt`,
  `MeshComponents.kt`).
  *(2026-11-28: macOS arm64 release binary 5.4 MB, Windows x86_64 release `.exe` 6.3 MB via `cargo xwin`, Android
  arm64 release split APK 5.3 MB; `cargo test --workspace`, golden vectors, `cargo xwin clippy`, and Gradle
  `assembleDebug` / `assembleRelease` / unit tests / `lintDebug` all green. Windows UI/DWM verified via `cargo xwin`
  compile — not yet executed on a physical Windows 11 machine.)*
- [x] Hub window responds to any size (2026-12-01): pages fill the full window width (the old 980 pt cap left
  over half of a maximized window empty), Messages / Calls / Screen Sharing grow to the window height, Home switches
  between stacked, 2×2 and one-row panels and shows more rows when tall, the sidebar is drag-resizable and becomes an
  icon rail below 900 pt, the minimum window drops from 820 × 560 to 640 × 480, and the Hub reopens at the size / zoom
  the user left it (memory only). Fixed content running off the right edge at small sizes (Settings segmented control,
  Home status text under its buttons). Guarded by `ui::layout_tests` (every page × 8 sizes, 640 × 480 → 3440 × 1440,
  no content past the window edge; `MESHLINK_SNAPSHOT_DIR=…` writes PNGs).
  *(Verified on `aarch64-apple-darwin`: fmt, clippy `-D warnings`, golden vectors; release binary 5.7 MB.
  `cargo test --workspace` failed once on the engine test `file_transfer_resumes_after_receiver_restart`
  (intermittent; fixed later the same day, see below); all other tests passed, and that test passed on a later engine run. Not run on Windows, and not yet exercised by hand in the live macOS window.)*
- [x] Active-call controls wrap below caller details at narrow widths, and the collapsed Hub title
  uses the space left by the connection controls.
- [ ] Browse files and photos of other devices (2026-12-02): `FS_*` messages `0x66`–`0x6a` (OPTIONAL, append-only; five
  new golden fixtures, existing ones unchanged, no version bump). Read-only, off by default per device ("Share My
  Files"). Desktop shares the personal folders (`share.rs`), Android shares photos, videos and, in the Full build with
  All files access, internal storage (`SharedFiles.kt`). Hub page Browse Files; Android File Transfers → Browse.
  Downloads reuse `FILE_OFFER`. *(Unit, golden and two-engine localhost tests; Android debug build, unit tests, lint.
  Release build installed on a Galaxy S23 Ultra
  (Android 17); `:svc` starts. Galaxy S23 Ultra listed the Mac's shared folders and downloaded
  a 6 B and a 40 MB file over Wi-Fi, SHA-256 identical (2026-12-02). Not yet run: browsing the phone from the Mac,
  photo previews, tablet, Windows, idle budgets not measured.)*
- [x] Received files are saved and reported once when the link drops after the last byte but before `FILE_DONE`
  (2026-12-02): a repeated offer joins the running check or is answered from a bounded list of saved files. This was the
  intermittent `file_transfer_resumes_after_receiver_restart` failure. The intermittent
  `restarted_peer_reconnects_and_its_clips_are_accepted` was a test timing fault (restart within the 2 ms its clips put
  the clock ahead). *(Engine suite 0 failures in 116 runs on `aarch64-apple-darwin`; new regression test fails 10/10
  with the fix off.)*
- [x] Android: a dial the network drops before it goes off-hook no longer leaves a "Calling…" card (2026-12-02). Android
  reports no state change for it, so End clears it at once and a one-shot 30 s timeout does otherwise (`CallTracker`).
  *(Unit tests; not repeated with a real call.)*
- [x] Android: a late `NsdManager` result after discovery stops no longer crashes `:svc` (2026-12-02; seen once in the
  previous build's crash log; not reproduced on demand).
- [x] Windows notifications no longer open a console (`CREATE_NO_WINDOW`) and Settings links no longer use `cmd`
  (2026-12-02; `cargo xwin clippy` only, not run on Windows).
- [x] Widget board + app-wide physics motion (2026-12-04; `docs/design-system.md` §5, §8). Desktop Hub page
  **Widgets** (`board.rs`, `ui/screens/board.rs`) and an Android Home section (`ui/board/`, `WidgetBoard.kt`):
  10 widget kinds in Small / Medium / Large / Extra Large on a packed grid, board and per-widget surface (Glass, Solid,
  Tinted, Gradient), color, corners, spacing, titles, edit-mode wiggle, fade speed; drag to reorder, pop-in, fade-out
  removal, jelly resize. New motion layer on both platforms: `bouncy` / `jelly` / `fade` springs, non-uniform press squash
  with jelly release, velocity stretch on toggles / segmented controls / sidebar selection, page-wide card cascade,
  direction-aware page transitions, and a Calm / Lively / Bouncy style (Settings → Appearance → Animations). No
  protocol change. Board config stays on the device (desktop `widgets.bin`, Android UI-process prefs).
  *(Verified on `aarch64-apple-darwin`: fmt, clippy `-D warnings`, `cargo test --workspace` incl. a widget-editor layout
  test over 8 window sizes, golden vectors; Windows type-check via `cargo xwin check`. Android: `assembleDebug`, unit
  tests (full + play, 7 new board tests) and lint (0 errors). Not yet run by hand in the live Hub window or on any
  Android device (none attached), not run on Windows, idle budgets not re-measured.)*
- [x] Native Android home-screen widget (2026-12-04; `docs/design-system.md` §8 "Native home-screen widget").
  One resizable `AppWidgetProvider` in `:svc` (`android-app/.../widget/`) with 10 kinds, 6 generated RemoteViews layouts
  and 15 size breakpoints (size map on Android 12+), Glass / Solid / Tinted / Gradient surfaces, 9 hues, a title toggle
  and Hide previews. A Compose setup / Reconfigure screen (UI process) shows a live RemoteViews preview. Content cross-fades
  through a two-page `ViewFlipper` with an overshoot. Redraws are event-driven from `MeshService` (≤ 1 Hz, none while
  idle, `updatePeriodMillis` 0). Taps run service actions, open the capture or picker activity, or open the app at a tab
  (new tabs: Clipboard, Hotspot, Activity). Recopy taps carry a clip hash so a stale widget never re-sends a different clip.
  No protocol change. macOS WidgetKit and the Windows Widget Board need Swift / MSIX packaging, which the AGENTS.md §2 stack
  does not cover, so they are deferred until an exception is decided.
  *(Verified: `assembleDebug`, unit tests and lint for the full and play flavors, all on JDK 21. That covers 11 new widget
  model tests (80 unit tests in total, 0 failures) and lint with 0 errors and no warnings in widget files. Not run on any
  Android device or emulator (none attached or installed). Not checked: on-launcher rendering, resize behaviour, taps,
  the `:svc` PSS budget and release APK size.)*

---

## 10. Risk register

| # | Risk | Likelihood | Mitigation / fallback |
|---|---|---|---|
| R1 | Android log-access consent dialog (13+) makes ADB mode annoying | High | Modes A–C are primary; D is opt-in; long-lived logcat process |
| R2 | Restricted SMS/call-log permissions block Play distribution | Certain | `full` vs `play` flavors (§4.5) |
| R3 | `acceptRingingCall` removed in a future Android | Medium | CallStyle notification action is primary path |
| R4 | One UI restricts P2P group / LOHS from FGS context | Medium | Launch transparent activity to create group; LOHS fallback; verify early in Phase 4 spike |
| R5 | macOS idle RAM over budget due to AppKit/objc runtime baseline | Medium | Measure in week 1; keep hub window destroyed; avoid loading CoreBluetooth/CoreWLAN until used. *Measured 2026-11-24: AppKit's live heap is ~5.5 MB; the overrun was freed start-up memory kept dirty by the default allocator. Fixed with `MallocSpaceEfficient=1` + `MallocMaxMagazines=1` (17 → 9.4 MB).* |
| R6 | Windows unpackaged toast activation fragility | Medium | COM activator + AUMID shortcut written by installer; fallback to tray balloon |
| R7 | Large-image decode spikes RAM | Medium | Passthrough-first policy; bounded transient budget; release memory after |
| R8 | Local network access permission enforced by future Android target SDK | High (eventual) | Wizard ready to request it; tracked per Android release |

---

## 11. Open questions for the team

1. Distribution: is Google Play a requirement, or is sideload / Galaxy Store acceptable for the `full` flavor?
2. Windows on ARM (Snapdragon X) as a first-class target in Phase 1, or Phase 4?
3. Should clipboard sync be automatic to all peers, or default to "push on copy, pull on paste" per device (privacy vs. latency)?
4. Is Shizuku acceptable as an optional dependency for real internet tethering?
