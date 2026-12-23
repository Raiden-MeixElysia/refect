# App updates

Refect checks GitHub Releases (`latest.json`) once at startup and on demand with **Check for updates** in **Settings → About**. Network errors do not affect audio.

When an update is available, the tray icon shows a dot, the tray tooltip names the version, and the tray menu adds an update item. Choosing **Install update** downloads the package, verifies its SHA-256 digest against `latest.json`, and stages a full replacement of the app. Choose **Restart Refect** to switch immediately, or let it apply on quit. If the install directory is not writable, **Open release page** opens the GitHub Release in your browser instead.

In-app updates are supported on Windows, macOS, and Linux. The manifest has no separate signature beyond the SHA-256 checksums. Users on 0.1.x must upgrade manually once.

## Supported packages

Releases ship native packages for Linux (x86_64 and arm64 `.tar.gz`), macOS (x86_64 and arm64), and Windows (x86_64 `.zip`). `refect-cli` is not bundled in release archives and must be built with Cargo.

## Publishing a release

Ensure the version in `nsh.json` matches `Cargo.toml`, then push a `v<version>` tag:

```sh
git tag v0.2.0
git push origin v0.2.0
```

The release workflow fails if the tag does not match `nsh.json`. It packages Linux (x86_64, arm64), Windows (x86_64), and macOS (x86_64, arm64), writes `latest.json`, and creates the GitHub Release.

## Recovery

If applying a staged update on quit fails, Refect writes the error to its log, stays on the previous version on the next launch, and prompts for the update again. Other download, verification, or installation failures keep the current version and show the error in **Settings → About**. You can download packages manually from [GitHub Releases](https://github.com/wixisse/refect/releases). Settings and saved presets live in the config directory and are untouched.
