# Refect project handoff

**Prepared:** 2026-12-22  
**Repository:** [`wixisse/refect`](https://github.com/wixisse/refect)  
**Branch and latest pushed revision at handoff start:** `main`, `92c216c` (`Improve preset library browsing`)

This document records the product direction and the work completed through the current conversation so another person can pick it up without reconstructing the chat history.

## What Refect is

Refect is a desktop parametric equalizer for shaping system audio. It has a 10-band editor, a PipeWire audio engine, local and downloadable presets, per-output preset behavior, a command-line client, and an optional Omarchy panel plugin. The app is useful without Omarchy; Omarchy integration is compatibility and an optional extension.

The README opening has now been rewritten in direct, neutral language, with optional Omarchy integration:

> Refect is a desktop equalizer for shaping system audio with a 10-band parametric EQ, live output routing, and a searchable library of downloadable presets. It includes a command-line interface and works with Omarchy through an optional panel plugin and live theme integration.

## Product goals from the conversation

- Keep the interface polished and readable, with no dither or pixel-cube background.
- Keep responsive/tiled mini mode compact while showing useful current-preset information.
- Make preset creation simple by default, with an Advanced view for the graph and exact filter controls.
- Make community presets downloadable on demand so the whole library is not bundled in the binary. Users can install, edit, keep, and remove them.
- Provide a thorough documentation website hosted from this GitHub repository.
- Keep Linux as the current supported platform, while planning the product and updater so future Windows/macOS support is possible.
- The GitHub-based update experience is implemented for Linux x86_64 and aarch64: background release checks, About-page controls and notes, an amber tray-icon dot/menu entry, verified download and staged executable replacement. Windows/macOS still need their own app/audio packages before they can update this way.

## Completed work

- Restored the plain sidebar and removed the former pixel/dither treatment from the main app and Omarchy plugin.
- Added responsive tiled-window layouts, a compact mini workspace, and faster layout/tab transitions.
- Added a Simple/Advanced preset-creation toggle. Advanced shows the graph and detailed EQ controls.
- Added a downloadable OPRA catalog: 12,594 generated profile JSON files across 6,230 products. The app fetches a searchable index and downloads an individual profile when installed. Results render in 100-item batches with **Load 100 more**.
- The preset library count now reads the number installed (for example, `7 installed`) without the `of 23` total.
- Added preset, JSON, CLI, build, architecture, theme, and plugin documentation and a GitHub Pages workflow.
- Most recent library and docs changes were pushed in commit `92c216c`.
- The latest app was rebuilt at the exact path used by this machine’s desktop launcher: `target/release/refect`.
- The README introduction now describes Refect without a product comparison.
- The app source version is now `0.1.2`. `.github/workflows/release.yml` builds Linux x86_64 and aarch64 binaries and publishes a GitHub Release when a `v*` tag is pushed. The first `v0.1.1` attempt failed because CI lacked `libxkbcommon-dev`; this is now included.
- Update checks use the GitHub latest-release endpoint, are cached for six hours, and verify the published asset's SHA-256 digest before replacing the running executable's path. Quit and reopen to run the new binary.

The OPRA export retains creator/details/source/license provenance in repository profile files. OPRA's source data is published under CC BY-SA 4.0; respect attribution and share-alike terms when updating the catalog.

## Repository map

| Area | Path | Notes |
| --- | --- | --- |
| Desktop app state and lifecycle | `app/src/main.rs` | Includes async catalog fetch, updater state and release-level app state |
| GitHub release updater | `app/src/updates.rs` | Release checks, digest validation and Linux self-update |
| UI | `app/src/view.rs` | Main EQ, responsive mini UI, preset creator, catalog, settings |
| DSP and preset formats | `crates/refect-dsp/` | Bands, filters, responses, import/export |
| Linux audio | `crates/refect-audio/` | PipeWire engine and output/application discovery |
| CLI | `crates/refect-cli/` | App control and offline preset commands |
| Omarchy plugin | `plugins/othmane.refect/` | Optional Quickshell/QML widget |
| Online preset catalog | `catalog/opra/` | `index.json` plus one JSON profile per item |
| Catalog generator | `scripts/import_opra.py` | Converts the OPRA JSONL database to Refect profiles |
| Documentation source | `docs/` | Jekyll source for GitHub Pages |
| Pages workflow | `.github/workflows/docs.yml` | Deploys the docs directory from `main` |
| Release workflow | `.github/workflows/release.yml` | Builds/publishes Linux release assets from version tags |
| Installer | `install.sh` | Builds and installs app, CLI, launcher and optional plugin |

## Build, install and review

From `/home/othmane-wadi/Projects/refect`:

```sh
cargo build --release --offline
./target/release/refect
```

The installed desktop entry at `~/.local/share/applications/refect.desktop` currently points directly to `/home/othmane-wadi/Projects/refect/target/release/refect`. Building with `CARGO_TARGET_DIR=/tmp/refect-target` does **not** update the app launched from the menu. It is a useful isolated build only.

The current agent environment has no GPU adapter, so GUI screenshots could not be rendered here. A successful compile confirms code integration but does not substitute for visual review on a real desktop.

## Documentation site

Live site: <https://wixisse.github.io/refect/>. GitHub Pages was enabled with workflow publishing and the documentation workflow rerun succeeded. Subsequent documentation pushes trigger the same workflow.

## Updater request: implementation considerations

The self-updater currently supports the Linux x86_64 and aarch64 assets produced by the release workflow. The shipped system-audio engine is PipeWire-based and the installer is Linux-specific. Do not claim Windows/macOS support until their app/audio packages and updater paths exist.

Before implementing, determine a release contract:

1. GitHub Releases is the versioned update source. CI publishes native Linux binaries for x86_64/aarch64 and GitHub asset metadata supplies SHA-256 digests.
2. The current updater downloads to a temporary sibling file, checks SHA-256, preserves executable permissions and atomically renames it into place. The app remains on its loaded image; About tells the user to quit and reopen.
3. Current limitations: only the Refect executable is replaced, the install folder must be user-writable, and the user restarts manually. Decide how to update the CLI/plugin alongside the app.
4. Windows/macOS still need their own audio backend, signing, packaging and updater path. Only offer a matching published asset.
5. Keep release notes and manual recovery instructions visible; update failure must not interrupt audio or remove the current binary.

The first release has not been published yet. The `v0.1.1` workflow failed because CI lacked `libxkbcommon-dev`. The dependency is now added, and source version `0.1.2` should be tagged and built as the first Linux release. Until that succeeds, the updater has no release asset to offer. Existing `0.1.0` and `0.1.1` installs will see the `0.1.2` release.

Do not use “pull a binary directly from GitHub main” as an update mechanism. Releases need a stable versioned artifact, integrity checks, and rollback/failure handling. First ship Linux updates; keep the update-check and UI interface platform-neutral so other platforms can implement their installers later.

## Suggested feature directions

- Volume-matched A/B comparison for reliable listening tests.
- Device-specific profiles and quick output switching with clear state.
- A limiter/headroom meter to guard against clipping after EQ boosts.
- Measurement-guided speaker/room correction for the user’s hardware and placement.
- Clearly labeled subjective listening packs (jazz, vocals, bass) separate from measured corrections.
- Optional crossfeed or spatial processing, implemented as independent modules so the core EQ stays focused.

Keep claims about sound-quality improvement grounded in measurements or explain when a preset is a personal preference.
