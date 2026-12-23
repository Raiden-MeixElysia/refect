# Build and install

## Requirements

- Rust stable 1.97 or later
- NSH CLI 0.10.1:
  - Linux and macOS: `curl -fsSL https://nsh.dev/install.sh | NSH_VERSION=v0.10.1 sh`
  - Windows PowerShell: `$env:NSH_VERSION='v0.10.1'; irm https://nsh.dev/install.ps1 | iex`
- Component submodule: `git submodule update --init --depth 1`
- Linux: `pipewire-pulse` and `pactl` (`pulseaudio-utils` on Debian/Ubuntu, `libpulse` on Arch), plus build packages `clang`, `libclang-dev`, `libpipewire-0.3-dev`, `pkg-config`, `libgtk-4-dev` (Debian/Ubuntu)
- macOS: macOS 14.4 or later
- Windows: at least two audio outputs

## Install and run

From the repository root:

```sh
git submodule update --init --depth 1
nsh run
```

Common development and packaging commands:

```sh
nsh check
nsh test App.test.tsx
nsh package --target linux .    # or windows, macos; output in .nsh/out
cargo build --release -p refect-cli
cargo test -p refect-core -p refect-dsp -p refect-audio -p refect-cli -p refect-native
```

On Linux, `./install.sh` packages the app into `~/.local/share/refect/app`, places a `refect` link and `refect-cli` in `~/.local/bin`, and installs icons, a desktop launcher, and the agent skill. `BIN_DIR`, `XDG_DATA_HOME`, and `XDG_CONFIG_HOME` override default paths. When Omarchy is detected, it also installs the bar plugin and restarts the shell.

Release archives (Windows x86_64 zip, macOS and Linux x86_64/arm64) do not include `refect-cli`; build it with `cargo build --release -p refect-cli`.

Closing the window keeps the equalizer active in the tray. Launching Refect again reopens the existing window on Windows and Linux (including desktops without a tray); on macOS the second process exits.

## Platform notes

- **Linux**: uses a PipeWire virtual output named `Refect` and routes equalized audio to the selected output.
- **Windows**: mutes the system default output, captures it, and plays equalized audio to a second output. The default output is excluded from the target list. Normal exit restores mute state; if Refect is force-killed, unmute the default output manually.
- **macOS**: uses a Core Audio process tap and needs only one output. First run requests system audio recording permission. Release packages are not notarized and must be allowed manually on first open. App volume is controlled by Refect and resets to 100% after restart.

## Development map

| Path | Purpose |
| --- | --- |
| `App.tsx`, `Main.tsx`, `src/` | NSH 0.10.1 UI, tray, updates, and session access |
| `ext/refect-native/` | Native Rust bridge for TSX: session thread, commands, online catalog |
| `crates/refect-core/` | Presets, settings, state machine, themes, and local control channel |
| `crates/refect-dsp/` | Parametric filter math and preset formats |
| `crates/refect-audio/` | Audio engine and per-platform backends |
| `crates/refect-cli/` | Live control and offline preset CLI |
| `vendor/ely/` | ELY NSH UI submodule (read-only) |
| `plugins/othmane.refect/` | Omarchy bar plugin |
| `docs/` | Manual and screenshots |
