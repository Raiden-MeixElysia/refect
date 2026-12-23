# Omarchy bar plugin

`plugins/othmane.refect` adds Refect to the Omarchy bar: a compact mark that opens a
popup with the current preset, quick preset switching, bypass, auto preamp, output
selection, auto-output following, and autoload linking. It shares the app's look and
appearance settings.

![Plugin bar mark](images/plugin-bar.png)

## Install

`./install.sh` detects Omarchy (via `/usr/share/omarchy`, `OMARCHY_PATH` or an
`omarchy` command), copies the plugin to
`~/.config/omarchy/plugins/othmane.refect`, runs `omarchy plugin validate`, enables it
on the right side of the bar, and restarts the shell. On systems without Omarchy the
plugin step is skipped and the standalone app and CLI are still installed.

Manual install:

```sh
rm -rf ~/.config/omarchy/plugins/othmane.refect
cp -R plugins/othmane.refect ~/.config/omarchy/plugins/othmane.refect
omarchy plugin validate ~/.config/omarchy/plugins/othmane.refect
omarchy-shell shell rescanPlugins
omarchy plugin enable othmane.refect right
omarchy-restart-shell
```

Omarchy disables QML hot reload, so after changing plugin files always run
`omarchy-restart-shell` to load the new code. Preview the bar widget with:

```sh
omarchy agent look plugin plugins/othmane.refect --out plugin-preview.png
```

## How it stays in sync

- **Command channel**: actions call `refect-cli --json <args>`; the widget parses the
  same envelope as the CLI and updates its status from the reply.
- **Instant status mirror**: the app rewrites `$XDG_CACHE_HOME/refect/status.json`
  atomically after state changes. While open, the widget watches that file
  (`FileView` with `watchChanges`), so preset/output/bypass changes in the app appear
  immediately instead of waiting for the 4-second fallback timer. The widget also watches
  `settings.json` and the Omarchy theme file so appearance changes sync without a full
  resync.
- **Appearance**: `status.appearance` carries the resolved palette, derived accent
  tints, corner factor, font, text scale, reduced-motion flag and selected extra theme,
  so the popup matches the app in every color scheme (System, Dark, Light, Omarchy) and
  extra theme. The bar mark uses the app accent (and error color while bypassed), the
  panel border uses the app border, and selects/buttons use the app's soft accent
  surfaces instead of the shell's own popup palette. Before status is first read from the app, the popup uses a dark Vercel-style palette. If the app later exits, the popup and bar mark keep the last received palette.
- **Settings and theme changes**: the widget also watches `$XDG_CONFIG_HOME/refect/settings.json` (default `~/.config/refect/settings.json`) and `~/.local/state/omarchy/current/theme/colors.toml` and refreshes status when they change.
- **Compact look**: the popup uses flat theme surfaces with no gradients, glow or drop
  shadows, thin icon buttons, borderless icon pills rather than outlined cards, and the
  app's rounded corners and font choices. Text is crisp without a shadow. A compact layout
  keeps the popup short; lists scroll when needed.
- **Motion**: panel reveal, preset and output selection, and expanding controls use short
  fades and eased state changes. They stop when reduced motion is enabled.

## Controls

- **Bar button**: left click toggles the popup; right click refreshes and closes. The mark uses the app accent, the error color while bypassed, or the bar foreground before status is read. Tooltip shows the active preset and bypass state.
- **Preset rows**: click to select an installed preset (AutoEQ entries appear only after
  they are installed in the app's Preset library; saved My presets always appear).
  Edited presets show a pencil; only edited presets show an accent revert control, and
  reset/revert affects just that preset's draft.
- **Bypass / Auto preamp / Auto output**: switches matching the app settings.
- **Outputs**: choose the equalized hardware output; **Output auto** follows the system
  default as hardware changes.
- **Autoload**: link the current preset to the current output, or unlink it.
- **Open Refect**: launches or focuses the app (`refect-cli open`).

## Requirements and troubleshooting

- Requires Linux with PipeWire and Omarchy, with `refect` and `refect-cli` on `PATH`. `./install.sh` installs both into `~/.local/bin`. Release archives do not include `refect-cli`; build it with `cargo build --release -p refect-cli`.
- If the popup shows offline, verify Refect is running and `refect-cli --json status` succeeds from a terminal.
- After changing plugin QML, run `omarchy-restart-shell` because Omarchy disables QML hot reload.
- If validation fails, run `omarchy plugin validate ~/.config/omarchy/plugins/othmane.refect` and fix reported errors before restarting the shell.
- The app and plugin share `settings.json` and the live status mirror (`status.json`). Do not edit `status.json` manually.
