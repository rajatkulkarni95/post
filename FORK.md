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

## Tracking upstream

The full upstream git history is preserved; fork commits sit on top of it. To merge new
upstream work:

```sh
git remote add upstream https://github.com/Tetraslam/post.git
git fetch upstream
git merge upstream/master
```
