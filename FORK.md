# Fork notes

This repository is a fork of **[Tetraslam/post](https://github.com/Tetraslam/post)** by
**Shresht Bhowmick** (© 2026, MIT License). The original author built the entire application —
this fork only carries small, clearly-listed modifications on top of the unmodified upstream
code and history.

- **Upstream:** https://github.com/Tetraslam/post
- **Original license:** MIT — preserved verbatim in [LICENSE](LICENSE), including the original
  copyright notice, as the license requires.
- **Fork maintainer:** Rajat Kulkarni (@rajatkulkarni95)

## Changes in this fork

### macOS titlebar: traffic lights get their own row

Upstream draws its UI from the very top of the window, so on macOS the system traffic lights
(red/yellow/green) overlap the sidebar header. This fork declares a 36pt titlebar through
Rune's native titlebar API and reserves a dedicated drag band at the top of the window:

- `app/src/main.rs`
  - `main()` now runs `rune::App::new(...).titlebar(rune::Titlebar::new(TITLEBAR_H)).run()`
    with `TITLEBAR_H = 36.0`, so macOS centers the traffic lights in that band.
  - `view()` reads the band height from `cx.chrome_insets().height` and lays the root out as a
    column: a `.window_drag()` band row on top, then the existing rail + main row below.
    Platforms that keep a native frame (X11, KDE) report a height of 0, so no band is added
    there and upstream behavior is unchanged.
- `app/src/views_overlays.rs`
  - `account_switcher_menu`, `send_from_menu`, and `view_otp_banner` take a `top` offset
    parameter so these content-anchored overlays stay aligned below the new band.
  - Overlays anchored to window coordinates or the pointer (command palette, help, quicklook,
    toasts, context menus) are unaffected.

Verified on macOS (Apple Silicon): both `postd` and `post` build clean with
`cargo build --release` and the app runs with the traffic lights clear of the UI.

### EML-33: Post app improvements (five subtasks)

All five subtasks of the EML-33 improvement list are implemented, each in its own commit:

- **EML-34 — ⌘ instead of Ctrl on macOS.** Rune reports the primary modifier as `Mods::cmd`
  everywhere, so shortcuts already answered to either key; the labels now name the modifier
  for the platform (`keys::show_key` / `mod_word`, applied in `keycap`, `keycap_plain`, the
  composer strip, send button, context menus, Settings blurbs, README).
- **EML-35 — accounts as workspaces.** A narrow stamp strip on the far left
  (`views_inbox::workspace_strip`, `STRIP_W = 52pt`) holds All inboxes plus one stamp button
  per account — active ring, unread dots, click to switch scope, right-click for the account
  menu. The Accounts list below the rail's mailbox actions is removed; `rail_width()` now
  means the whole left chrome so all layout math follows.
- **EML-37 — subtler background.** The envelope-lining pattern's tint/print intensities are
  roughly halved (frame and pocket tiles) and the paper grain softened; values in
  `state.rs::ensure_tiles_built`.
- **EML-38 — custom themes from two colors + contrast logic — PARKED (commented out).**
  Implemented and then disabled at the maintainer's request: the UI entry points (Custom
  segment, swatch rows, keyboard rows) are commented out in `views_overlays.rs`/`state.rs`,
  `resolved_theme` falls back to built-in dark, and saved Custom prefs migrate to Dark on
  load. The derivation code (`theme::derive`, `contrast`, preset lists) is kept intact and
  marked `EML-38 PARKED` for easy restoration — uncomment the marked blocks to re-enable.
- **EML-39 — motion setting.** Settings > Appearance gains a Motion row (Full / Reduced)
  wired to Rune's `cx.reduced_motion`; off follows the system's reduce-motion preference.

## Tracking upstream

The full upstream git history is preserved; fork commits sit on top of it. To merge new
upstream work:

```sh
git remote add upstream https://github.com/Tetraslam/post.git
git fetch upstream
git merge upstream/master
```
