---
layout: default
title: Refect Documentation
description: Build, use and customize Refect.
---

# Refect

Refect is a 10-band parametric equalizer for Windows, macOS 14.4+, and Linux (PipeWire, including Omarchy). This site is the manual for the desktop app, preset files, `refect-cli`, and the Omarchy panel plugin.

The preset library combines local saved presets, bundled AutoEQ profiles, and an optional online OPRA catalog with 12,594 community headphone profiles loaded in batches of 100.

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
| [Build and install](BUILDING.html) | Requirements, NSH and Cargo builds, Linux installer and platform notes |
| [App updates](UPDATES.html) | GitHub release checks, integrity verification and supported packages |
| [Architecture](ARCHITECTURE.html) | UI, audio backends, state, control channel and preset storage |
| [Themes](THEMES.html) | Color schemes, typography, themes and appearance synchronization |
| [Omarchy plugin](PLUGIN.html) | Plugin controls, installation, status sync and troubleshooting |

## Project links

- [Source code on GitHub](https://github.com/wixisse/refect)
- [Report an issue](https://github.com/wixisse/refect/issues)
- [Releases](https://github.com/wixisse/refect/releases)

The Pages workflow in `.github/workflows/docs.yml` builds this directory as a GitHub Pages site when documentation changes land on `main`.
