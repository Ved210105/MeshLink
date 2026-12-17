# Hands-Free Call Audio & Cross-Device Call Controls

Status as of 2026-11-29 (call-audio architecture v2). Goal: place, answer, talk hands-free in, and hang up Android cellular
calls seamlessly from **macOS**, **Windows 11**, **Android Tablet**, and **Android Phone**.

## Summary

| Platform | Voice Audio Path | Call & Audio Controls |
|---|---|---|
| **macOS** (Apple Silicon) | **Bluetooth HFP (HF role)** via `IOBluetoothHandsFreeDevice` (wideband mSBC + CVSD), with automatic **Phone Speakerphone** fallback if Bluetooth is not paired | Dial, Answer, Decline, Busy SMS, Silence, End Call, Computer Mic Mute / To Phone, or Phone Speakerphone & Mute over LAN |
| **Windows 11** (`x86_64`) | **Bluetooth HFP** via WinRT `PhoneLineTransportDevice` when permitted (Phone Link / packaged `phoneLineTransportManagement`), with automatic **Phone Speakerphone** fallback on unpackaged `.exe` | Dial, Answer, Decline, Busy SMS, Silence, End Call, Live Phone Speakerphone On/Off & Phone Mic Mute over LAN |
| **Android Tablet** | Automatic **Phone Speakerphone** on remote dial/answer (unless a headset is active on the phone) | Dial, Answer, Decline, Busy SMS, End Call, Live Phone Speakerphone On/Off & Phone Mic Mute over LAN |
| **Android Phone** | Handset earpiece, speakerphone, or connected Bluetooth/wired headset | Full local dialer, Speakerphone On/Off, Mic Mute, End Call, plus ownership-protected remote call gateway |

---

## 1. Why cellular call audio is never streamed over LAN

Android protects `AudioSource.VOICE_CALL`, `VOICE_UPLINK`, and `VOICE_DOWNLINK` behind
`CAPTURE_AUDIO_OUTPUT` (`signature|privileged|role`), and `CallStreamingService` (Android 14+) is a
system-only role. Verified on both physical test devices (`SM-S918B` S23 Ultra on Android 17 / API 37
and `SM-X610` Galaxy Tab S9 FE on Android 16 / API 36). MeshLink therefore uses two complementary,
zero-cloud native paths:

1. **Bluetooth Hands-Free Profile (HFP)** between the desktop (HF) and Android phone (AG), carrying
   two-way voice audio directly through the computer's microphone and speakers.
2. **Automatic Phone Hands-Free Speakerphone + Live LAN Audio Controls (`CallAction`)** whenever
   a call is placed or answered from Windows 11, Android Tablet, or a Mac without Bluetooth HFP
   paired — so the user can immediately talk hands-free without unlocking or picking up the phone.

---

## 2. Call-audio architecture v2 (2026-11-29)

The v1 design opened the Bluetooth link on every ring, on every computer, and had the phone force
its speaker 250 ms after a remote answer. Live diagnosis on the test devices showed why that was
unreliable: every paired computer raced for the phone's single voice (SCO) link; the phone's
auto-speaker stole the route from the computer; a phone with Bluetooth off produced page timeouts
(`result 329`) and an endless "Connecting…"; Windows could not open the link at all when
unpackaged; and nothing was logged. v2 replaces the guessing with explicit intent and phone-reported
state.

### 2.1 Rules
1. **Only intent opens Bluetooth.** Ringing never touches the link. Only the computer where the user
   presses *Answer* or *Call* opens it — so several paired computers can no longer fight over one call.
2. **The phone is the source of truth** for Bluetooth power, connected hands-free devices, the
   device carrying voice, and the active route. It broadcasts `CALL_AUDIO` (`0x37`, OPTIONAL,
   `CallAudioStatus`) on every change and whenever a peer connects (`CallAudioMonitor.kt`).
3. **Desktop announces intent before acting.** It sends `CallAction::PreferBluetooth` (11) before
   `Answer`/`Dial`. For 15 s the phone does not force speaker (`CallController.PREFER_BT_WINDOW_MS`);
   the desktop sends `SpeakerOn` itself if its link fails, and the phone falls back on its own only if
   no external route ever opened.
4. **Fail fast, never hang.** Phone Bluetooth off → immediate speaker fallback plus a *Turn On Phone
   Bluetooth* button (`CallAction::BluetoothOn` (10) → system enable prompt + notification on the
   phone). Connect deadline 9 s per gateway entry, then the next duplicate entry (macOS keeps stale
   same-name pairings), then speaker. Voice-link refusals retry at 0.7 / 1.6 / 3.2 s, then speaker.
5. **Audio confirmation by address.** The desktop compares the phone's reported SCO device with its
   own adapter address (`HfBackend::local_address`) to show *Audio on this computer* only when it is
   true.
6. **Everything is logged locally** (`<app data>/meshlink.log`, `diag.rs`; no numbers or names).

### 2.2 Components
| Layer | File | Role |
|---|---|---|
| Wire | `meshlink-proto/src/msg/call.rs` | `CallAction` 10/11, `AudioRoute`, `CallAudioStatus` (`0x37`); golden `call_audio.bin`, other fixtures byte-identical |
| Engine/FFI | `session.rs`, `meshlink-ffi/src/lib.rs` | `BroadcastCallAudioStatus` / `CallAudioStatusReceived`; `broadcast_call_audio_status()` for Kotlin |
| Desktop bridge | `desktop-agent/src/handsfree.rs` | Platform-independent state machine: gateway choice, timeouts, retries, fallback, phone commands (unit-tested) |
| macOS | `platform/macos/handsfree.rs` | `IOBluetoothHandsFreeDevice` (mSBC + CVSD), `IOBluetoothHostController.addressAsString` |
| Windows | `platform/windows/handsfree.rs` | `PhoneLineTransportDevice` connect + `AudioRoutingStatusChanged` events, `BluetoothAdapter.BluetoothAddress` |
| Android | `CallAudioMonitor.kt`, `CallController.kt`, `MeshService.kt` | State broadcast, `prefer_bluetooth` window, `bluetooth_on` prompt; route intents bypass call-ownership checks (they never act on the call) |

### 2.3 macOS 27 declines hands-free voice (verified 2026-11-29)
On this test Mac (macOS 27.2.1, Apple Silicon) the HFP control link connects fine, but `bluetoothd`
declines every SCO/eSCO request from the phone (`SCO/eSCO reject (HOST_REJ_RESOURCES) …
connect-accept declined`, 21 of 21 attempts over 3 days, 0 accepted), and the agent's own
`transferAudioToComputer` returns `0xE00002C7` ("Failed to open SCO connection"). Voice cannot reach
the Mac through any public API, so v2 handles it instead of retrying forever:

- After one failed call the bridge writes `<app data>/handsfree-voice-blocked`, drops the hands-free
  link and stops connecting on later calls (`HfpLink::VoiceBlocked`, "Audio stays on phone").
- Giving up never steals audio from the phone's own headset: if the phone reports another HFP device,
  no `SpeakerOn` is sent and the call stays on that headset; otherwise the phone uses its speaker.
- The phone re-asserts the speaker for 3 s after a desktop gives up (Samsung Telecom resets the
  route to the earpiece when a hands-free device disconnects), yielding to any headset.
- "Try Bluetooth Again" (pre-call only) clears the marker, e.g. after a macOS update.
- A phone's "SCO connected" report is never taken as proof of audio on the computer (it reports
  that while still asking); only the local stack's callback counts.

### 2.4 Windows limitation
`PhoneLineTransportDevice` needs the restricted `phoneLineTransportManagement` capability, i.e. a
packaged (MSIX or sparse-identity) build. The unpackaged `.exe` gets `DeniedBySystem`; the bridge then
falls back to the phone speaker immediately with a clear status line instead of hanging.

### 2.5 Verification status
- Unit tests: bridge state machine (ringing never connects, BT-off fast fail, timeout → duplicate →
  speaker, SCO retries, address confirmation, link drop). Windows code: `cargo xwin clippy` only —
  not run on a Windows machine.
- Live (2026-11-29, S23 Ultra + MacBook, carrier test number): phone `CALL_AUDIO` reports reach the
  Mac; with the voice-blocked marker set, a call dialed on the Mac does not touch Bluetooth and goes
  straight to the phone speaker (user-confirmed). Voice on the Mac's speakers is impossible on this
  macOS (2.3). Windows hands-free voice not tested on hardware (needs a packaged build).

## 3. Previous details (v1, still accurate where not superseded above)


### macOS Bluetooth HFP (`desktop-agent/src/platform/macos/handsfree.rs`)
- Loaded dynamically via `NSBundle` (`/System/Library/Frameworks/IOBluetooth.framework`); zero idle
  dirty memory when no call is active.
- Advertises `ECAndOrNRFunction (1<<0) | CLIPresentation (1<<2) | RemoteVolumeControl (1<<4) |
  EnhancedCallStatus (1<<5) | CodecNegotiation (1<<7)` so modern Android 14–17 / One UI gateways
  negotiate wideband 16 kHz mSBC eSCO cleanly alongside CVSD fallback.
- Initializes unmuted full-gain input/output (`inputVolume = 1.0`, `outputVolume = 1.0`).
- `HandsFreeBridge` (`desktop-agent/src/handsfree.rs`) handles both incoming (`on_ringing` →
  `on_answer_here`) and outgoing (`on_dial_here` → `on_offhook` / `CallSetup(2|3)`) race conditions:
  if LAN `OffHook` arrives before Bluetooth RFCOMM finishes connecting, `lan_offhook` triggers
  `transferAudioToComputer` immediately upon `HfpEvent::Connected { code: 0 }`.

### Windows 11 Bluetooth HFP + LAN Speakerphone (`desktop-agent/src/platform/windows/handsfree.rs`)
- Queries paired Bluetooth HFP phones via `PhoneLineTransportDevice::GetDeviceSelectorForPhoneLineTransport(Bluetooth)`
  and `DeviceInformation::FindAllAsyncAqsFilter`, running connection attempts on a background worker
  thread (`meshlink-win-hfp`) so WinRT async calls never block the UI loop.
- When running as a standalone unpackaged `.exe` without `phoneLineTransportManagement`, Windows
  returns `DeviceAccessStatus::DeniedBySystem`; `HandsFreeBridge` surfaces a clear status line while
  the active call card provides 1-click **Speaker On/Off** and **Mute/Unmute** over LAN.

### Android Ownership, Outgoing Call Seeding & Auto Speakerphone (`CallController.kt`, `CallMonitor.kt`, `MeshService.kt`)
- **Ownership on Dial & Answer**: Both `onDialCommand` and `onCallCommand("answer")` record
  `callOwner = fromId` on the Phone so the originating desktop or tablet can hang up (including
  while an outgoing call is still in dialing setup with `callId == 0`) and toggle speaker/mute,
  while preventing other peers from interfering with someone else's call.
- **Outgoing Call Seeding**: `CallMonitor.seedOutgoingCall(number)` increments `callId` and records
  the dialed number prior to `CALL_STATE_OFFHOOK` so `CALL_STATE` broadcasts carry accurate caller
  and contact metadata.
- **Smart Auto Speakerphone**: When `remoteOrigin = true` (dialed or answered from Mac, Windows, or
  Tablet) and `isExternalAudioActive()` is `false` (no active Bluetooth SCO/BLE headset or wired
  headset), `CallController` sets `TelecomManager.EXTRA_START_CALL_WITH_SPEAKERPHONE = true` and
  routes `AudioManager.setCommunicationDevice` to `TYPE_BUILTIN_SPEAKER` (with timed re-checks
  across Telecom mode transitions, yielding automatically if a Bluetooth HFP SCO link opens).
- **Wire Protocol**: `CallAction` (`open_enum!` `u8` in `meshlink-proto/src/msg/call.rs`) appends
  `SpeakerOn = 6`, `SpeakerOff = 7`, `MuteOn = 8`, `MuteOff = 9` with zero wire break to existing
  frames or golden vectors.
