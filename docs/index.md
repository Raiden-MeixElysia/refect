---
layout: default
title: Refect Documentation
description: Build, use and customize Refect.
---

# Refect

Refect is a 10-band parametric equalizer for PipeWire. This site is the user and developer manual for the desktop app, preset files, `refect-cli`, and the Omarchy panel plugin.

The preset library combines local saved presets with an optional online OPRA catalog. It searches more than 12,000 community headphone profiles and loads results in batches, so a large library stays quick to browse.

![Refect equalizer](images/eq.png)

## Get started

- [Install and run Refect](BUILDING.html#install-and-run)
- [Check for and install app updates](UPDATES.html)
- [Use the equalizer and preset library](PRESETS.html)
- [Create, import and edit presets](PRESETS.html#create-a-preset)
- [Understand preset JSON files](JSON.html)
- [Use `refect-cli`](CLI.html)
- [Install and troubleshoot the Omarchy plugin](PLUGIN.html)

## Guides

| Guide | What it covers |
| --- | --- |
| [Presets](PRESETS.html) | Finding, installing, editing, creating, importing and exporting presets |
| [JSON and file formats](JSON.html) | Refect JSON, EasyEffects JSON, AutoEQ text, settings and status files |
| [Command line](CLI.html) | Live control, offline preset commands, JSON output and file paths |
| [Build and install](BUILDING.html) | Linux dependencies, Cargo build, installer, desktop launcher and development |
| [App updates](UPDATES.html) | GitHub release checks, integrity verification and supported packages |
| [Architecture](ARCHITECTURE.html) | UI, audio engine, state, IPC and preset storage |
| [Themes](THEMES.html) | Color schemes, typography, themes and appearance synchronization |
| [Omarchy plugin](PLUGIN.html) | Plugin controls, installation, status sync and troubleshooting |

## Project links

- [Source code on GitHub](https://github.com/wixisse/refect)
- [Report an issue](https://github.com/wixisse/refect/issues)
- [Releases](https://github.com/wixisse/refect/releases)

The Pages workflow in `.github/workflows/docs.yml` builds this directory as a GitHub Pages site when documentation changes land on `main`.
