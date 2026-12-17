# Measurements — 2026-11-24 (macOS agent idle footprint)

Follow-up to [`2026-11-24-sync-fix.md`](2026-11-24-sync-fix.md), where the macOS agent measured
17 MB `phys_footprint` idle (1 peer, popup closed) against the ≤ 15 MB budget (AGENTS.md §1, plan
risk R5). Everything below was measured on this Mac (Apple Silicon, macOS 27.2.1), release build
(`cargo build --release -p meshlink-agent --target aarch64-apple-darwin`, fat LTO, stripped,
4.9 MB), inside an ad-hoc-signed `.app` bundle with the project `Info.plist`, launched through
LaunchServices (`open`), popup closed.

## Result

| Condition | Before | After | Budget |
|---|---|---|---|
| Idle, 1 peer connected | **17 MB** (peak 17 MB) | **9.4 MB** (peak 9.6 MB) | ≤ 15 MB ✅ |
| Idle, 0 peers | 15–16 MB | 9.0–9.8 MB | ≤ 15 MB ✅ |
| Idle, 1 peer, CPU over 120 s | 0.13 % | 0.23 % | ≤ 0.5 % ✅ |
| Idle after capturing a 5.3 MB PNG copied on the Mac (0 peers) | 19 MB | 14 MB | ≤ 15 MB ✅ (see open items) |
| Stripped binary (arm64) | 4.8 MB | 4.9 MB | ≤ 8 MB ✅ |

"Before" = the same build with `MallocSpaceEfficient=0 MallocMaxMagazines=0` (rows 1–3; libmalloc
default behaviour), or the build without this change (row 4). The 17 MB in row 1 reproduces the
installed app's number from the earlier measurement.

## Where the memory went (before)

`footprint`, `vmmap --summary`, `heap -s` and `malloc_history -callTree` (with
`MallocStackLogging=1`) on the idle agent, 0 peers, 16 MB total:

| Category | Dirty | What it is |
|---|---|---|
| Malloc (default zone) | 9.6 MB | **5.5 MB live, 4.1 MB free but still dirty (43 %)** |
| Malloc metadata | 1.4 MB | one magazine per CPU core |
| `__DATA_DIRTY` / `__DATA` / `__AUTH` | 2.4 MB | system frameworks' writable data |
| page tables, stacks (9 threads), misc | ~2 MB | |

The 5.5 MB of live heap is almost all AppKit, not MeshLink code (call tree):

- `+[NSApplication sharedApplication]` → display-mode tables (`SLDisplayCopyAllDisplayModes`): 1.15 MB
- `NSStatusBar _statusItemWithLength:` (status-item window, Metal device list): 1.1 MB, plus the
  status-item scene connection: 0.7 MB
- `NSApplication init` → menu bar / WindowServer connection: 0.55 MB
- menu symbol images (separator, submenu chevron via CoreSVG/CoreUI): ~0.45 MB
- MeshLink's own threads (tokio engine, mDNS, clipboard): ~0.2 MB

So the lever was not our allocations but the freed AppKit start-up memory that the default magazine
allocator keeps dirty, plus per-core magazine metadata.

## What changed

1. **Allocator settings** (`desktop-agent/src/platform/macos/memory.rs`, called first thing in
   `main`): libmalloc runs with `MallocSpaceEfficient=1` and `MallocMaxMagazines=1`. libmalloc reads
   these only when the process image is set up, so if they are missing the agent re-execs itself
   once (`execve`: same pid, same arguments). A variable that is already set, to any value, is left
   alone.

   | libmalloc settings (0 peers, launched from the shell) | idle `phys_footprint` |
   |---|---|
   | default | 16 MB |
   | `MallocMaxMagazines=1` | 14 MB |
   | `MallocSpaceEfficient=1` | 12 MB |
   | both (shipped) | 10 MB |

2. **Clipboard image reads** (`desktop-agent/src/platform/macos/clipboard.rs`): `NSPasteboard`
   keeps every `dataForType:` result cached in the process until the clipboard changes, so each
   captured image stayed resident twice. Image flavors (PNG/JPEG/TIFF) are now read through a
   short-lived Carbon `PasteboardRef` (HIServices, not deprecated) that is released right after.
   Text, type checks and `changeCount` still use `NSPasteboard`. Same 5.3 MB image: `CFData` bytes
   left in the heap went from 5.35 MB to 5 KB, and the footprint from 19 MB to 14 MB.

3. **Engine resend copy** (`meshlink-engine/src/session.rs`, `remember_local`): the last local clip,
   kept so a peer that connects within `RESEND_WINDOW` (20 s) still gets it, was kept forever: up
   to `RESEND_MAX_IMAGE` (4 MiB) of image bytes. A one-shot timer now drops it when the window
   ends. This measurement doesn't exercise it (the test image was 5.3 MB, over the 4 MiB cap, so
   it was never kept). Checked by `cargo test -p meshlink-engine` (16 pass) and code review only.

Tried and dropped: `malloc_zone_pressure_relief(NULL, 0)` after start-up and after each burst of
activity released 0 bytes and changed nothing. On macOS libmalloc does not madvise tiny/small
regions in pressure relief.

Checked:
- Re-exec: one process (same pid), arguments kept (`--flag-test` / `--pair` visible in `ps`), both
  variables in its environment. Launched through LaunchServices, the launchd job
  `application.dev.meshlink.agent.*` kept tracking the same pid. The installed app the parent
  session rebuilt at 23:08 shows both variables too (`ps eww`).
- An explicit `MallocSpaceEfficient=0 MallocMaxMagazines=0` is respected (no re-exec).
- 1-peer run: Noise session up and kept alive across keepalives for > 2.5 min.
- Image capture with the Carbon reader: the captured history item matches the old path in size.
  Heap "non-object" bytes were 7.13 MB in both builds.

## Method (reproducible)

The installed `/Applications/MeshLink.app` was left running and untouched (replacing it changes the
ad-hoc signature and triggers a Keychain prompt). Measurements used a scratch copy of the workspace
with one patch, `secret_store()` → `MemorySecretStore` (no Keychain access, fresh identity), run
as a bundle with `HOME` pointed at a scratch folder so the lock file and LaunchAgent plist stay out
of the real home:

```bash
env -u MallocNanoZone open -n --env HOME=<scratch>/home MemTest.app          # after
env -u MallocNanoZone open -n --env HOME=<scratch>/home \
    --env MallocSpaceEfficient=0 --env MallocMaxMagazines=0 MemTest.app       # before
footprint -p <pid> ; vmmap --summary <pid> ; heap -s <pid>
top -pid <pid> -l 2 -s 120 -stats pid,time,faults,sysbsd,cpu
```

`env -u MallocNanoZone`: the shell this ran from exports `MallocNanoZone=0`, which an agent
started by launchd or Finder does not have.

- **1 peer:** a second scratch-only patch had one test agent dial the pairing URI that another
  test agent printed with `--pair` (via the engine's existing `EngineCommand::PairWithUri`). The
  dialing agent (no popup) was measured once paired. The `a=` port in the URI had to be corrected
  by hand: `--pair` builds the QR before the engine reports a fallback port, which only matters
  when two agents share one machine.
- **Image row:** a scratch-only patch made the agent capture whatever was already on the
  clipboard at start-up (read-only), so no clipboard write reached the real paired devices.

## Open items (not fixed here, need a decision)

- **Images written to the clipboard keep their TIFF resident.** `write_png` adds `public.tiff`
  for older apps. Pasteboard data stays in the writer's memory while it owns the clipboard. With
  the same 5.3 MB PNG (a 48 MB uncompressed TIFF), a standalone test process stayed at +48 MB after
  `writeObjects` until the clipboard changed; PNG alone added nothing. So each image received from
  a peer leaves the agent tens of MB over budget until the user copies something else. Options:
  write PNG only, or offer TIFF lazily through an `NSPasteboardItemDataProvider`.
- **Clip history keeps image bytes in RAM** by design (newest image always kept, up to 12 MiB in
  total). A history holding a 5.3 MB image is what puts row 4 at 14 MB. Option: keep history images
  in a cache file and read them back on re-copy, as Android already does.
- Windows: unchanged (`tune_allocator()` is a no-op there). It can't be built on this Mac (`ring`
  needs a Windows SDK) and nothing was measured.
- 4 peers and the 8K-screenshot transient peak were not measured. `MallocSpaceEfficient` also turns
  off libmalloc's large-allocation cache, so large transcode buffers go back to the OS on free.
- The installed app (real identity, tablet + phone) was not measured idle: during this work it had
  the popup open and an image on the clipboard (52 MB, peak 239 MB, build from 23:08 without
  changes 2–3).
- If the app is ever signed with the hardened runtime, re-check that libmalloc still honours these
  variables (`ps eww <pid>` shows them; `footprint` should stay ~10 MB).
