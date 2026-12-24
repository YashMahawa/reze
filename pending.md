# Reze GPUI — Pending Fixes & Parity Checklist

This checklist records the original `eabb6fa4` baseline on `GPUI-experimental`. Check the updates below before picking up an item.

## Integration updates — 20 December 2026

- **Fonts and controls.** The macOS font-kit feature and smoke guard landed in `7889dad2`, slanted Manrope in `0cd2cc9a`, and a centred minus icon in `530b36b0`. Check the installed app version before diagnosing an old binary.
- **Picture memory.** The SVG source index survives eviction of duplicate artwork (`7930ac1b`). The shared font database and encoded byte budgets (`9ffbc026`) use incremental accounting (`5ccfa946`). Nearby decoded diagram detail has a separate 16 MiB per-pane allowance (`f15931a7`). Zoom release still needs profiling on long notes.
- **Lists and callouts.** Live draws nested markers (`12fa7cde`) and indexes their offsets once per build. Read, Live and drag previews share a fixed callout icon inset.
- **Step decks.** Adjacent-picture queuing (`27ddf5c3`) now isolates hidden steps and gives visible jobs priority. Finger-tracking swipes and presenter mode remain open.
- **Layout.** Rounded tables, reduced chrome height and responsive shortcut keycaps have landed. The original comparisons below remain useful for remaining gaps such as table copy and frosted overlays.

Rules:
- Stay strictly on `GPUI-experimental` (never touch `main`, Android, GTK, or draft PRs #298–#301).
- Small, focused commits matching existing style (`GPUI: ...`, `GPUI Read: ...`, `GPUI Settings: ...`, `GPUI Viewer: ...`).
- Reference quality bar: GTK 4 build (`desktop/linux-gtk`) and Android Material 3 Expressive feel.
- Test side-by-side in the private headless desktop (`caelestia-agent-desktop`) on real notes:
  - `/home/yash/Downloads/Federated Unlearning.reze`
  - `/home/yash/Documents/Sem 3/IML/Majors/IML Revision (L17-34).smd`
  - `/home/yash/Downloads/dsa notes pre quiz 3 (1).reze`
  - `/home/yash/Downloads/Lethe paper.reze`
- Reuse existing Mac mini (`yash@yashs-mac-mini.local`) Docker builder (`reze-gpui-linux-x86_64-builder:u24`) and shared Cargo volumes; no duplicate clones or SDK downloads. Note: `appimagetool` needs `--runtime-file` fetched via `curl -L` (avoiding 302 error) and bytes 8..11 zeroed for Rosetta 2.

---

## 1. User-Reported Issues (Top Priority)

### 1.0 CRITICAL — macOS renders zero text (blank UI shells/buttons/tabs)
- Repro confirmed directly on the Mac mini with `Reze GPUI.app`: every quad, pill, slider, and SVG icon renders, while **100% of text glyphs are completely missing**.
- Exact runtime warning printed on launch:
  `[WARN  gpui_platform_macos::platform] gpui_platform_macos was compiled without the 'font-kit' feature, so no text will be rendered.`
- Root cause: `desktop/gpui/Cargo.toml:21` specifies `gpui_platform = { version = "0.3.0", features = ["x11", "wayland"] }` without `"font-kit"`. In `gpui_platform` `0.3.0`, `font-kit = ["gpui_platform_macos/font-kit"]` is required for macOS text rendering (and is a no-op on Linux/Windows).
- Fix: add `"font-kit"` to `gpui_platform` features in `desktop/gpui/Cargo.toml` (update `Cargo.lock` properly), and add a macOS smoke check / CI assertion that fails if that warning appears or screenshots contain no rendered text. (Note: CLT-only Macs without Xcode Metal compiler also need `--features gpui_platform/runtime_shaders` when building locally.)
- Rebuild `~/Applications/Reze GPUI.app` on the Mac mini after fixing and verify real text/math/diagram rendering.

### 1.1 Plus / minus icons (`−` / `+`) look bad
- Both the zoom bar (`desktop/gpui/src/workspace.rs:1027-1029`) and Settings › Reading steppers (`desktop/gpui/src/settings_panel.rs:814-816`) reuse `desktop/icons/Minimize.svg` (a window-minimize bottom-aligned bar) as the minus sign alongside `Plus.svg`!
- Replace with a proper optically centered `Minus` / `Remove` vector icon paired with balanced `Plus` stroke weight and sizing (keeping `Minimize.svg` only for the window minimize button at `workspace.rs:910`).
- Also check `desktop/gpui/src/viewer.rs` (line 428 uses `"Minimize"` for zoom out too).

### 1.2 Missing frosted blur where GTK has it
- GTK reference: `desktop/linux-gtk/src/style.css:50` (`backdrop-filter: blur(12px)` so Hyprland blurs behind translucent windows) and `desktop/linux-gtk/src/glass.rs` (`31 KB`) for frosted menus (`style.css:1294`), popovers/dropdowns (`style.css:1302`), and modal/Settings dialog scrims (`style.css:1308`).
- GPUI currently uses flat translucent fills (e.g. `gpui::hsla(0.0, 0.0, 0.0, 0.32)` scrim in `settings_panel.rs:109`, opaque `surface_low` mode bar in `workspace.rs:1062`, unblurred menus/overlays) with zero backdrop blur.
- Add window backdrop/compositor blur support where GPUI allows it on Linux/macOS/Windows, plus frosted/blurred overlays for Settings scrim, menus/popovers, and floating controls to match GTK (`glass.rs`). Respect reduced motion / low-power fallbacks cleanly.

### 1.3 Two-finger smooth tracking swipe between Step Deck cards (Android / GTK feel)
- GTK reference: `desktop/linux-gtk/src/step_cards.rs:4, 346-376, 457` (touchpad horizontal drag/swipe tracks fingers 1:1 with axis locking so vertical scrolling still scrolls the page, lifts/snaps to next or previous card or back to current card).
- GPUI currently jumps instantly on button/dot click only (`read.rs` / `page.rs` `StepNav`).
- Implement finger-tracking horizontal swipe gestures on Step Decks (two-finger touchpad `ScrollDelta::Pixels` with horizontal axis lock) that smoothly slide the current and adjacent card under the fingers and spring-snap to next/previous/current on release. Respect `crate::theme::expressive()` / reduced motion.

### 1.4 Preload previous & next Step Deck cards + unified rolling cache
- Currently, GPUI only builds and submits render jobs for the **active** step (`current`) of an `reze-steps` deck (`desktop/gpui/src/read.rs:step_deck`). Switching to Next/Previous stalls while LaTeX, SVGs, Mermaid diagrams, and images in the newly opened step are typeset/rasterized for the first time.
- GTK reference: `desktop/linux-gtk/src/step_cards.rs:202` (`graphics.preload()` preloads adjacent slides!).
- Fix both:
  1. **Preload `current - 1` and `current + 1` steps** in the background (enqueue their `Formula` / `Svg` / `Raster` / `File` jobs at lower priority behind the visible step, without rendering them on screen until switched).
  2. **Unify ad-hoc caches into a disciplined rolling cache:** instead of separate disconnected caches with high count-based limits and sudden evictions, keep a coherent viewport/deck-aware rolling cache (evicting least-recently-used entries under a byte budget and prioritizing visible items first, then adjacent cards/overscan in scroll direction).

---

## 2. RAM Optimization (Why Reze GPUI uses more RAM than Discord GPUI)

Measured on this laptop (Linux, `Reze-GPUI-agy-x86_64.AppImage` at `eabb6fa4`):
- Note on the "18 MB" readout: `PID 606919` (17.7 MB) is only the AppImage FUSE mount wrapper; the actual app (`AppRun`, `PID 606915`) used **482.6 MB RSS / 405.4 MB PSS / 313.7 MB Private_Dirty**.
- Single-note side-by-side (`Federated Unlearning.reze`): **GPUI 281 MB RSS / 195 MB PSS / 119 MB Private_Dirty** vs **GTK 190 MB RSS / 108 MB PSS / 60.5 MB Private_Dirty**.
- macOS GPUI idle is already ~72 MB, so the Linux gap comes from Reze's caches and engines rather than GPUI itself:

Root causes to fix:
1. **Per-thread `usvg::fontdb`:** `desktop/macos-native/src/render_cache.rs:549-573` uses `thread_local! OPTIONS` calling `load_system_fonts()` + all 12 embedded fonts independently on every thread that parses an SVG. Share one initialized font database (`OnceLock<Arc<...>>` or single dedicated parse database) across threads.
2. **Count-based instead of byte-budgeted caches:** `desktop/macos-native/src/render_cache.rs:31, 226-231` caps by *count* (up to **24,000** `FormulaImage` entries, **6,000** formula PNGs, **1,000** SVGs + `svg_texts`, **750** SVG PNG rasters, **200** raw files) instead of a tight byte budget (plus `evict_half` in `1a363c06` is FIFO, not LRU). Switch to byte-budgeted LRU (keeping active/visible items hot).
3. **Double image storage + decoded RGBA textures:** `render_cache` keeps compressed PNG bytes while `desktop/gpui/src/pictures.rs` and `gpui/src/note_view.rs` (`cb220dd5`'s `MAX_DETAILS = 8` overscan) keep uncompressed `4 × W × H` `RenderImage` frames alive. Review whether keeping compressed PNGs after decoding active `RenderImage`s is needed, and cap `FigureDetail` by **decoded byte budget** (not just count = 8) so huge zoomed diagrams can't blow past ~40–60 MB.
4. **Verify repeated-zoom IML RSS** before and after (Codex previously reduced IML repeated-zoom RSS from 852 MiB → 502 MiB in `560bfe7a`; re-measure after `cb220dd5` and after the byte-budget changes).
5. **In-process Typst overhead:** Check if Typst's font/eval state stays resident unnecessarily after batch typesetting finishes.

---

## 3. Visual & UX Parity Gaps Found Side-by-Side (GPUI vs GTK)

Verified against GTK (`Reze-0.8.0-beta.3-PR298-304-x86_64.AppImage`) in `/tmp/sbs-{fed,iml,dsa}-{1,2,3}.png`:

1. **Tables (`sbs-iml-3.png`, `sbs-fed-2.png`, `sbs-dsa-2.png`):**
   - GPUI: sharp 90° rectangular outer corners, heavy boxy vertical gridlines, deep saturated maroon header (`dsa notes`), no Copy button.
   - GTK: **rounded outer corners**, softer **horizontal-only row dividers**, calm surface-tinted header, and a **top-right Copy button** on hover/header.
2. **SVG / Mermaid diagram cards (`sbs-iml-2.png`, `sbs-dsa-2.png`):**
   - GPUI: charts and diagrams float bare directly on the page background.
   - GTK: every diagram/chart sits inside a **rounded border card** with subtle padding (and hover copy affordance).
3. **Top chrome height & responsive toolbar (`sbs-iml-1.png`, `sbs-fed-1.png`):**
   - GPUI: header + tab bar (`54 px`) + mode bar (`64 px`) = ~**170 px** total chrome height; at `954 px` width it hides the centre-lock toggle (threshold `1060 px` in `workspace.rs:1049`) while keeping `− [slider] +`.
   - GTK: ~**142 px** total chrome height, keeping the centre-lock toggle visible alongside fullscreen and `%` pill even at `954 px`.
4. **Callout icon spacing (`sbs-fed-1.png`, `sbs-iml-3.png`):**
   - The lightbulb/warning icon sits ~2 px from the callout title (`How to read this`, `Traps`), feeling cramped compared with GTK's wider horizontal gap.
5. **Reading heading & body scale (`sbs-fed-1.png`, `sbs-iml-1.png`):**
   - GPUI's H1 titles and body text render noticeably larger/heavier at `100%` than GTK at `105%`. Compare computed `body_size` and heading multipliers against GTK's CSS.
6. **Step Deck presenter & badge:**
   - GPUI now has the padded progress track, `STEP N · N / M` eyebrow, symmetric padding, nested child card framing (`Code` / `Callout` / `Quote`), and pill footer (`‹ Previous`, expanding dot indicator, `Next ›`) working in both Read and Live.
   - Still missing vs GTK (`desktop/linux-gtk/src/step_cards.rs`): **fullscreen presenter button** on the card header, top-right **`1 / N` pill badge**, and optional **keyboard Left/Right/Home/End** navigation when focused on a deck (without breaking horizontal pan when zoomed and unlocked).
7. **Settings UI parity across all 11 pages (especially Keyboard shortcuts):**
   - User reports multiple Settings sections still look noticeably worse / uglier in GPUI than in GTK and Android Material 3 Expressive, explicitly calling out **Keyboard shortcuts** (`desktop/gpui/src/settings_panel.rs`) plus surrounding pages.
   - Audit **every** Settings page side-by-side against GTK (`desktop/linux-gtk/src/settings.rs`, `app_pages.rs`, `appearance.rs`, `agent_setup.rs`) and Android Material 3 Expressive at both wide (`1912×1072`) and narrow (`635×1072`) widths and `100%`/`125%`/`150%` interface scales:
     - **Keyboard shortcuts (`settings_panel.rs`):** redesign keycap/shortcut badges and row spacing/grouping/dividers/reset button so they match GTK/M3 Expressive (split multi-shortcut labels like `Ctrl+N / Ctrl+Shift+N` into crisp keycap pills instead of a wide flat monospace oval `w(230.0)`, tighten row rhythm, add clear recording state & conflict feedback, and match GTK's reset action styling).
     - **Appearance / Reading / Writing / Language / Accessibility / Python / Updates / Storage / AI agents / About (`settings_panel.rs`, `python_page.rs`, `agents_page.rs`):** tighten card padding/typography/hierarchy, align supporting text and trailing controls, eliminate awkward stacked/clipped rows at narrow widths and larger scales, and replace any hand-rolled plain controls with proper Material 3 Expressive styling matching Android/GTK (including `−`/`+` stepper icons above, `Python` radio & package chips/input row, `Updates`/`Storage`/`About` button treatments, and `ChoiceTile`/`SwitchTile` divider rhythm).
8. **Zoom stutter under CPU cap & 144 Hz check:**
   - Codex previously noted visible pauses during repeated zooms when the laptop CPU was capped at 1.2 GHz; profile `prepare` / `zoom_preview` / `render_cache` during zoom drags and verify on a real 144 Hz Hyprland display (plus physical touchpad pinch & two-finger pan).

---

## 4. Minor / Already-Done Reference Notes
- Keep Codex's queued review message (`01a2941b-f3f3-7cd2-a98a-7637ee3ea8ef` on thread `01a29002-e9ee-7d52-8857-3dae1d1885b8`) in mind if Codex also resumes: it was asked to review `25517870..eabb6fa4`.
- GPUI already beats GTK on launch speed (`IML Revision` rendered instantly while GTK was still blank in `sbs-iml-1.png`) and inline code wrapping (`sbs-dsa-2.png`). Do not regress those.
- Also clean up `/tmp/reze-run-gpui` (1.7 GB of old QA binaries) when safe.
