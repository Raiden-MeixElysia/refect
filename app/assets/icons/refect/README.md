# Refect icons

Papercraft icons for Refect, drawn in the active Musou theme palette. The four faders are the colored part; the background stays the theme body/transparent.

## Files

- `refect.svg` / `refect.svg.tpl` — 512×512 app icon: theme `icon_body` tile with an `icon_edge` border and hard shadow, faders in the `icon_main` → `icon_main_end` gradient.
- `refect-tray.svg` / `refect-tray.svg.tpl` — 64×64 tray icon: transparent background, gradient faders widened to fill the box.
- `refect-<size>.png` — app icon at 16, 22, 24, 32, 48, 64, 128, 256, 512 px.
- `refect-tray-<size>.png` — tray icon at 16, 22, 24, 32, 48, 64 px.
- `refect-tray-32.rgba`, `refect-tray-64.rgba` — raw straight-alpha RGBA (4096 and 16384 bytes) for `rune::TrayIcon::rgba`.

The `.tpl` files use Papercraft theme roles (`icon_main`, `icon_main_end`, `icon_body`, `icon_edge`, `icon_shadow`); the other files are resolved for the current theme.

## Tray usage

```rust
use rune::{TrayIcon, TraySpec};

const PIXELS: &[u8] = include_bytes!("assets/icons/refect/refect-tray-32.rgba");
let icon = TrayIcon::rgba(32, 32, PIXELS.to_vec());
let spec = TraySpec::new("refect", "Refect", icon);
```

Use `refect-tray-64.rgba` with `TrayIcon::rgba(64, 64, ...)` for HiDPI trays.
