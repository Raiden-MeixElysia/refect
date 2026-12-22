# Refect AI handoff

Use this file when continuing the project in another AI coding session. Read it together with `docs/HANDOFF-HUMAN.md`, `AGENTS.md`, and the current source. This is a context handoff, not a claim that every item below is implemented.

## Current checkout

- Repository: `/home/othmane-wadi/Projects/refect`
- Remote: `https://github.com/wixisse/refect.git`
- Branch: `main`
- HEAD at handoff start: `92c216c Improve preset library browsing`; current source has subsequent local handoff/updater edits that may not yet be committed.
- Workspace version: `0.1.2`, Rust edition 2024.
- Build entry point: `cargo build --release --offline`
- Menu launcher: `~/.local/share/applications/refect.desktop`, `Exec=/home/othmane-wadi/Projects/refect/target/release/refect`
- In-app updater source is in `app/src/updates.rs`; release assets currently target Linux x86_64 and aarch64.
- The current environment has no graphics adapter. Rust builds work; GUI screenshot rendering fails with “No suitable graphics adapter found.”

## Instructions for next work

The user explicitly asked to create human and AI handoffs **before** changing the README introduction or starting updater work. That prerequisite was satisfied before implementing those features. Both handoffs have since been updated to capture the implementation.

### README introduction

The first paragraph of `README.md` has been rewritten in neutral product terms. It describes Refect as a system-audio equalizer with a 10-band editor, output routing, downloadable presets, CLI and optional Omarchy integration. It does not name or compare another product. The architecture opening is also neutralized; format documentation still describes supported import/export formats.

### GitHub update experience

User wants the installed application to display an update indicator (they referenced a development build app icon that signals updates) and update itself by downloading from GitHub, ideally on any platform. Current product reality: Linux + PipeWire; no Windows/macOS audio backend or installers. The first update phase is now implemented for Linux x86_64/aarch64; do not claim the other platforms work.

The implementation uses GitHub's latest-release API, checks that the asset URL belongs to this repository, and requires its GitHub `sha256:` digest. It downloads under a temporary sibling path, verifies SHA-256, preserves executable mode and atomically renames the new executable over the current path. The running app stays on the loaded image; About says to quit/reopen. The tray gets an amber update dot, update tooltip and **Update available** menu action. About shows version/release notes and Check/Install actions. Release CI runs on `v*` tags with native x86_64 and ARM64 Ubuntu runners.

Relevant implementation files: `app/src/updates.rs`, `app/src/main.rs`, `app/src/view.rs`, `app/Cargo.toml`, `Cargo.toml`, `.github/workflows/release.yml`, `docs/UPDATES.md`, README and docs index. About uses `env!("CARGO_PKG_VERSION")`.

The `v0.1.1` workflow failed on both architectures because CI lacked `libxkbcommon-dev`. That dependency has been added and source version bumped to 0.1.2. Commit/push the fix, then tag `v0.1.2` so Actions creates the first release assets. Verify Actions and the Release before declaring this live. Until the first release exists, the app's update check can report that no release is available. Source version 0.1.2 lets 0.1.0/0.1.1 installs detect it.

## Features and state already completed

1. EQ app with 10 parametric bands, graph, faders, settings, per-output behavior, CLI and PipeWire engine.
2. Responsive tiled/mini mode and faster animations; simple/advanced preset creator.
3. Optional Omarchy bar plugin, theme integration, preset selection.
4. OPRA online preset export: 12,594 profile files, index with 6,230 products, creator/details metadata, individual downloads. Catalog files are in `catalog/opra/`; generator is `scripts/import_opra.py`.
5. Preset library now says “N installed” and reveals online results in batches of 100 via **Load 100 more**. Search matches across product, vendor, creator, details.
6. Jekyll docs source in `docs/` is successfully deployed by `.github/workflows/docs.yml` to `https://wixisse.github.io/refect/`; Pages is enabled for workflow publishing.
7. README intro rewritten. Workspace version 0.1.2, release workflow and updater UI/backend added.
8. Rebuild into `target/release/refect` after the latest version bump; this is the desktop launcher path. Avoid confusing it with `/tmp/refect-target`.

## Relevant repo map

- `app/src/main.rs`: app state, lifecycle, online catalog fetch, async workers, version/settings fields.
- `app/src/view.rs`: UI composition, catalog, create preset Advanced toggle, settings and transitions.
- `app/src/prefs.rs`: persistent preferences/theme mode.
- `crates/refect-dsp`: EQ/filter model and import/export.
- `crates/refect-audio`: PipeWire virtual sink and audio processing.
- `crates/refect-cli`: CLI and IPC client.
- `plugins/othmane.refect`: Omarchy Quickshell/QML plugin.
- `catalog/opra/`: exported community profiles and index.
- `scripts/import_opra.py`: regenerates OPRA data.
- `docs/`: website and manuals.
- `install.sh`: Linux installer and optional Omarchy plugin refresh.

## Cautions and checks

- OPRA profile data is CC BY-SA 4.0 and must retain attribution. Do not mix subjective authored profiles into the OPRA license bucket.
- App supports Linux/PipeWire only today. Keep any update UI explicit about what release assets actually exist.
- The user wants a dependable update experience, so include failure states, offline behavior, hash/signature checks, atomic or staged installation, rollback safety, and docs.
- Do not run tests unless the user asks. Build with `cargo build --release --offline` for verification.
- If writing to the repo target or `.git` outside the active workspace, use the required approved escalation. Previous turns successfully built and pushed through approved commands.
- User values action and continuity. Do not re-ask for already stated authorization; provide a concrete implementation and then push when the user’s current request authorizes it.

## Conversation chronology (condensed)

- User continued an earlier OpenCode Refect session; restored the previous sidebar and removed dither/pixel-cube backgrounds from app/plugin.
- Requested plugin reload, fast/fine interaction motion, tiled mini mode; clarified mini mode should retain minimal current-page information, not full graphs and sliders.
- Requested a large online preset catalog, presets for peripherals and subjective genres, cross-platform future plans, and a full documentation website hosted on GitHub.
- Specified preset install/remove/edit should be simple; asked for an Advanced section during preset creation.
- Earlier commits added the online catalog, docs site source, and simple/advanced preset creation. The library was improved to remove “x of y installed” and progressively load more entries.
- Most recent change pushed in `92c216c`.
- Latest user request: create these handoffs first, rewrite README intro without mentioning EasyEffects, and add a visible GitHub-based in-app updater, with an ambition for all future platforms. Pages are now enabled and the docs deployment succeeded. The first release failed for missing `libxkbcommon-dev`; the workflow fix is pending, followed by a `v0.1.2` release attempt.
