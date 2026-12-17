# MeshLink Design System — "Glass"

One visual language for macOS, Windows 11, Android phone and Android tablet.
Implementations:

| Platform | Tokens | Components |
|---|---|---|
| macOS + Windows (egui) | `desktop-agent/src/ui/theme.rs` | `desktop-agent/src/ui/widgets.rs`, `icons.rs`, `motion.rs` |
| Android (Compose) | `android-app/.../ui/theme/MeshTheme.kt` (`MeshTokens`) | `android-app/.../ui/theme/MeshComponents.kt` |

Rule: a value that appears here must come from the token files, never be typed inline in a screen.

## 1. Color

Semantic roles, not raw hues. Light / dark pairs.

| Role | Light | Dark | Use |
|---|---|---|---|
| `canvas` | `#F5F5F7` | `#161618` | Window / screen background (warm neutral, never pure white or black) |
| `sidebar` (glass) | `#ECECEE` @ 82 % | `#232326` @ 78 % | Navigation surfaces; translucent where the platform can blur |
| `surface` | `#FFFFFF` | `#232325` | Cards, grouped lists |
| `surface-raised` | `#FFFFFF` | `#2C2C2E` | Hovered cards, popovers, dialogs |
| `fill` | `#000000` @ 5 % | `#FFFFFF` @ 7 % | Secondary buttons, keypad keys, inactive segmented track |
| `separator` | `#000000` @ 8 % | `#FFFFFF` @ 8 % | Hairlines between rows |
| `stroke` | `#000000` @ 10 % | `#FFFFFF` @ 10 % | Card edges |
| `glass-highlight` | `#FFFFFF` @ 70 % | `#FFFFFF` @ 9 % | 1 px top edge on glass surfaces ("lit edge") |
| `text` | `#1D1D1F` | `#F5F5F7` | Primary text |
| `text-secondary` | `#6E6E73` | `#A1A1A6` | Supporting text |
| `text-tertiary` | `#A1A1A6` | `#6E6E73` | Placeholders, timestamps |
| `accent` | `#0071E3` | `#0A84FF` | Primary actions, selection, links |
| `green` | `#28A745`→`#34C759` | `#30D158` | Online, call, success |
| `orange` | `#FF9500` | `#FF9F0A` | Attention, paused, pending consent |
| `red` | `#FF3B30` | `#FF453A` | Destructive, end call, failure |
| `purple` / `teal` / `indigo` / `pink` | system hues | system hues | Device and app avatars only |

Soft variants (`*-soft`) are the hue at 12 % (light) / 18 % (dark) and are used for tinted
icon wells and status pills. Text on accent is always white.

## 2. Typography

macOS uses SF Pro (system), Windows uses Segoe UI Variable, Android uses the system sans (Roboto /
One UI Sans). Sizes are in pt (desktop) and sp (Android). Never larger than `display`.

| Token | Desktop | Android | Weight |
|---|---|---|---|
| `display` | 26 | 30 | Semibold — hero numbers, dialer digits use their own scale |
| `title` | 20 | 22 | Semibold — page titles |
| `headline` | 15 | 17 | Semibold — card titles |
| `body` | 13 | 15 | Regular |
| `callout` | 12 | 14 | Regular — secondary lines |
| `caption` | 11 | 12 | Regular / Medium — timestamps, section labels (UPPERCASE allowed only here) |

## 3. Spacing, radius, elevation

Spacing scale (4-pt grid): `4 · 8 · 12 · 16 · 20 · 24 · 32 · 40`.
Page gutters: desktop 2.5 % of the page width (20–48), Android phone 16, tablet 24.

Desktop Hub sizing: pages use the full window width (no fixed max width). Window minimum 640 × 480.
Sidebar 232 by default, drag its edge for 200–340 (≤ 40 % of the window); below 900 wide it becomes a
76-wide icon rail (labels in tooltips, counts as dots). Card grids pick 1, 2 or all-in-one-row columns;
Messages, Calls and Screen Sharing grow to the window height. Covered by `desktop-agent/src/ui/layout_tests.rs`.

| Radius | Value | Use |
|---|---|---|
| `xs` | 6 | Tags, small icon wells |
| `sm` | 8 | Buttons, fields, nav items |
| `md` | 12 | Cards, list groups |
| `lg` | 18 | Sheets, dialogs, floating panels |
| `pill` | 999 | Status pills, segmented thumbs, call buttons |

Elevation is expressed with soft shadows, never heavy borders:
`level-0` none · `level-1` y 1 blur 3 @ 6 % · `level-2` y 6 blur 18 @ 10 % (hover, popovers) ·
`level-3` y 16 blur 40 @ 18 % (dialogs, floating dialer controls).

## 4. Materials

Glass is reserved for navigation (sidebar / rail / bottom bar), floating toolbars, dialogs and
call controls. Content cards are opaque `surface` for legibility.

* macOS: real behind-window blur (sidebar is translucent over a blurred desktop).
* Windows 11: Fluent-style solid layer + subtle tint (no blur in a GL surface).
* Android 12+: translucent bar over content with tonal fill; blur only where `RenderEffect` is
  supported and never on scrolling content.

## 5. Motion

All motion communicates state. Springs, not linear tweens. Every animation is a spring that settles
and stops, so an idle window or screen draws no frames (AGENTS.md §1: no timer faster than 2 Hz while
idle). Desktop (`desktop-agent/src/ui/motion.rs`) and Android (`ui/theme/MeshPhysics.kt`,
`MeshTheme.kt`) share the same tokens: stiffness = ω², damping ratio = ζ.

| Token | Spring (stiffness / damping ratio) | Duration equivalent | Use |
|---|---|---|---|
| `snappy` | 700 / 0.86 | ≈ 180 ms | Press-in, toggles |
| `smooth` | 380 / 0.92 | ≈ 280 ms | Selection indicator, page transitions, card expand |
| `gentle` | 200 / 1.0 | ≈ 420 ms | Status changes |
| `bouncy` | 484 / 0.5 | ≈ 350 ms, one overshoot | Arrivals, releases, swatch rings, badges |
| `jelly` | 289 / 0.28 | rings ≈ 600 ms | Impulse wobble after a tap, drop or resize |
| `fade` | 484 / 1.0 | ≈ 300 ms | Opacity in / out |

### Animation style (Settings → Appearance → Animations)

One app-wide dial, stored with the widget board (desktop `widgets.bin`, Android
`meshlink_widgets` prefs, UI process only):

| Style | Effect amplitude | Spring change |
|---|---|---|
| Calm | × 0.35 | damping raised to ≥ 0.9 (no overshoot) |
| Lively (default) | × 1.0 | as specified |
| Bouncy | × 1.7 | stiffness × 0.85, damping × 0.7 (min 0.12) |

### Physics vocabulary

* **Press squash:** non-uniform — width to `1 − 0.035·a`, height to `1 − 0.055·a` (`a` = amplitude)
  with `snappy`; release springs back past rest with `jelly`. A tap too quick to reach full depth gets a
  downward velocity kick so it still visibly wobbles. Whole controls squash (fill included).
* **Jelly kick:** a value resting at 0 that rings after an impulse: `scaleX = 1 + j`, `scaleY = 1 − j`.
  Used on click, drop, widget resize and count-badge changes.
* **Stretch from velocity:** moving parts (toggle knob, segmented thumb, sidebar selection) stretch
  along their travel by `min(|v|·k·a, 0.3)` and slim on the cross axis; zero at rest.
* **Cascade:** cards composed in the first 700 ms of a page pop in one after another (35 ms steps,
  max 12): fade, 10–14 pt rise and 0.965 → 1 scale on `bouncy`. Anything shown later appears at once,
  so scrolling and live updates never replay it. Desktop applies it as a post-paint deform, so layout
  never moves.
* **Page change:** direction-aware. Going deeper zooms forward (new page 0.94 → 1 with a short slide
  from the trailing side, old page swells to 1.03 and fades); going back plays the mirror image.
* **Wiggle:** edit-mode rocking, ±1.4° at ≈ 2.1–2.5 Hz with a per-item phase and period, only while
  edit mode is on (user-driven, not idle).
* Online/offline: status dot cross-fades color; connecting pulses at ≤ 1 Hz (never faster than 2 Hz).
* Reduce Motion (macOS *Reduce motion*, Windows *Animation effects off*, Android
  *Remove animations*): amplitude is 0, every spring snaps to its target and wiggle, cascade and jelly
  are off; opacity fades remain ≤ 120 ms.

## 6. Iconography

* macOS / Windows: one in-house stroke icon set (`icons.rs`) on a 20-pt grid, 1.6-pt round-cap strokes,
  drawn as vectors — crisp at any DPI, no font or image assets.
* Android: Material Symbols Rounded (core set) plus the in-house vectors in `MeshIcons.kt`, all at 1.75 dp
  stroke weight equivalence.
* Icons sit in tinted wells (`*-soft` fill, `xs`/`sm` radius) when they label a category.

## 7. Accessibility

* Text contrast ≥ 4.5 : 1 for body, ≥ 3 : 1 for large text in both themes.
* Touch targets ≥ 48 dp (Android), click targets ≥ 28 pt (desktop).
* Every icon-only control has a content description / hover tooltip.
* Theme follows System by default; Light / Dark overrides persist (`settings.bin`, `MeshPrefs`).

## 8. Widget board

The desktop Hub's **Widgets** page and the Android Home screen's **Widgets** section show the same
customizable board (`desktop-agent/src/board.rs`, `android-app/.../ui/board/WidgetBoardModel.kt`).

* **Kinds:** Mesh Status, Devices (desktop: Battery), Clipboard, Calls, Messages, Notifications,
  Hotspot, Transfers, Quick Actions, Activity.
* **Sizes on a packed grid:** Small 1×1, Medium 2×1, Large 2×2, Extra Large 4×2. Desktop uses 2, 4 or
  6 columns by window width; Android uses 4 on phones and 6 on tablets. Packing is first-fit, so small
  widgets fill holes beside large ones. Each kind has its own layout per size (stat → summary → list →
  two-column list).
* **Customize:** board surface (Glass, Solid, Tinted, Gradient), board color (Automatic or one of eight
  hues), corner radius 8–30, spacing 6–24, titles on/off, edit-mode wiggle (Off, Subtle, Normal, Wild),
  fade speed (Slow, Normal, Fast) and the app-wide animation style. Each widget can override size,
  surface and color.
* **Edit mode:** Edit button or long-press. Tiles wiggle; drag to reorder (the dragged tile lifts,
  tilts with its speed and the others glide out of the way); tap to select and restyle; "−" fades a
  widget out and shrinks it before it is removed; the size chip cycles S → M → L → XL with a jelly
  resize and content cross-fade. New widgets pop in.
* Persistence: versioned and tolerant of unknown values (desktop postcard `MLW1`, Android text `MLW1`).
  The board never leaves the device.

### Native home-screen widget (Android)

One resizable launcher widget (`android-app/.../widget/`) that follows the same look as the board.

* **Kinds:** Mesh, Clipboard, Devices, Alerts, Calls, Messages, Hotspot, Transfers, Activity and
  Shortcuts (a one-tap "Send clipboard" button at 1×1 that grows into a launcher of four actions).
* **Sizes:** six generated layouts (Small, Medium, Large, Extra Large, plus tall Large and tall Extra
  Large) and 15 breakpoints. The breakpoints add list rows as the widget gets taller, and shrink to a
  bare number at 1×1 and to a single line for a 4×1 strip. Breakpoint heights grow with the system
  text size, so large text drops a row instead of clipping it. Android 12+ gets a size map, so the
  launcher switches layout on resize by itself. Older versions pick the layout from the reported
  size (`HomeSpec.pick`).
* **Customize (setup screen, and Reconfigure on Android 12+):** what it shows, surface (Glass,
  Solid, Tinted, Gradient), color (Automatic or one of nine hues), title on/off, and **Hide
  previews**, which shows clip text, message bodies and alert text as "Hidden". The setup screen
  previews the real widget layout with sample data, and the frame springs between sizes.
* **Motion:** each layout has a two-page `ViewFlipper`. New content is drawn into the hidden page
  and the flipper switches to it, so the launcher cross-fades old to new: fade in 260 ms, and scale
  0.94 → 1 with a slight overshoot (`anim/widget_fade_in` / `widget_fade_out`). A newly placed or
  resized widget fades in the same way.
* **Taps:**
  * In the service: pause/resume, start/stop hotspot, ring the first online device, copy the latest
    one-time code, clear alerts, and recopy a clip.
  * Open their own screens: send clipboard (the translucent capture activity) and send files (the
    picker).
  * Any other tap opens the app at the matching tab.
* **Safety:**
  * A clip recopy carries the hash of the clip it showed. If history has moved since the widget was
    drawn, the service recopies the matching clip or nothing, never a different one.
  * One-time codes are never displayed.
  * Hotspot passphrases never reach the widget.
* **Cost:**
  * The provider runs in `:svc` and reads live state directly (no Compose, no IPC).
  * Updates are event-driven: at most one redraw a second while state changes, nothing when content
    is unchanged, and no timers while idle (`updatePeriodMillis="0"`).
  * Times are absolute ("14:05", "Mon"), so they never go stale between redraws.
  * Light/dark colors resolve on the launcher on Android 12+. On older versions the service redraws
    when night mode or text size changes.

