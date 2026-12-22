# App updates

Refect checks GitHub Releases in the background when the installed version has not checked in the last six hours. Open **Settings → About → App updates** to check immediately or install a release. Network errors do not block audio or the rest of the app.

When a newer supported release is available, Refect shows the version and release notes in About. Its system tray icon gets a small amber dot, the tooltip names the update, and the tray menu includes an **Update available** action. Choose **Install** to download the published Refect binary. The app checks the binary against GitHub's SHA-256 asset digest before writing it next to the current executable and atomically replacing the executable. Quit and reopen Refect to run the new version.

The update is installed to the path from which Refect is running. The containing folder must be writable by the current user. If the install came from a system package manager or a protected folder, use that package manager or the GitHub release page instead.

## Supported packages

The release workflow currently creates native Linux binaries for **x86_64** and **aarch64**. The desktop app and audio engine currently target Linux with PipeWire. Windows and macOS need their own audio backends, release packages, signing and updater flows before in-app updates can be enabled there. The update UI does not claim support for a platform until a matching release asset exists.

## Publishing a release

Push a version tag such as `v0.2.0`. The release workflow builds the current Refect desktop app on native Linux runners, uploads one binary per supported architecture, and publishes the assets as a GitHub Release. GitHub exposes each uploaded asset's SHA-256 digest in release metadata; the app requires that digest before it will install an update.

```sh
git tag v0.2.0
git push origin v0.2.0
```

Update the Cargo workspace version before tagging. Keep the tag version and `CARGO_PKG_VERSION` in sync. Review release notes and the Actions build result before announcing the release.

## Recovery

If download, digest validation or replacement fails, Refect keeps running the current binary and shows the error in **Settings → About**. Use the [GitHub Releases page](https://github.com/wixisse/refect/releases) to download a matching asset manually. User settings and saved presets live in the Refect config directory and are not part of the update.
