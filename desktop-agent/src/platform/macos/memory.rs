//! Space-efficient `malloc` settings for the macOS agent (idle budget ≤ 15 MB, AGENTS.md §1).
//!
//! Most of the agent's idle heap is AppKit's, not ours: display-mode tables, the status-item
//! window and scene, menu symbol images (~5.6 MB live). With the default magazine allocator the
//! blocks AppKit frees during start-up stay dirty in per-CPU magazines, so the default zone held
//! 9.6 MB of dirty pages for 5.5 MB of live data (43 % free, 1.4 MB of magazine metadata), and
//! `malloc_zone_pressure_relief` releases nothing on macOS. Measured on 2026-11-24
//! (`docs/measurements/2026-11-24-idle-footprint.md`):
//!
//! | settings                                      | idle `phys_footprint` |
//! |-----------------------------------------------|-----------------------|
//! | default                                       | 16 MB                 |
//! | `MallocMaxMagazines=1`                        | 14 MB                 |
//! | `MallocSpaceEfficient=1`                      | 12 MB                 |
//! | both                                          | 10 MB                 |
//!
//! `MallocSpaceEfficient` makes libmalloc return whole free pages to the kernel as they are
//! freed and drops the large-allocation cache; `MallocMaxMagazines=1` keeps one magazine instead
//! of one per CPU. The cost is a few extra `madvise` calls and less parallel allocation, which
//! an agent that is idle almost all the time, with a handful of threads, does not notice.
//!
//! libmalloc reads these variables once, while the process image is set up, so they cannot be
//! switched on from `main`. They are supplied by whoever launches the agent:
//! - LaunchServices (Finder, Spotlight, Dock, `open`, Restart): `LSEnvironment` in `Info.plist`;
//! - the login LaunchAgent written by `autostart.rs`: `EnvironmentVariables`.
//!
//! The agent used to `execve` itself with the variables set instead. That broke the menu-bar
//! icon: on macOS 27 a LaunchServices-launched app that re-execs keeps running, but the system
//! never places its `NSStatusItem` (the item's window stays 0 pt tall and is absent from the
//! accessibility tree). Verified on 2026-11-27: `open MeshLink.app` → no icon with the re-exec,
//! icon at x=1676 without it. Never re-exec the agent.

/// libmalloc tuning variables and the values launchers must set.
pub const MALLOC_TUNING: [(&str, &str); 2] =
    [("MallocSpaceEfficient", "1"), ("MallocMaxMagazines", "1")];
