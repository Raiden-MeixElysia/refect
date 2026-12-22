//! GitHub release checks and integrity-checked Linux self-update.

use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::PathBuf;

const LATEST_RELEASE: &str = "https://api.github.com/repos/wixisse/refect/releases/latest";
const MAX_RELEASE_JSON: usize = 2 * 1024 * 1024;
const MAX_BINARY_BYTES: usize = 128 * 1024 * 1024;
const CHECK_INTERVAL_SECS: u64 = 6 * 60 * 60;

#[derive(serde::Serialize, serde::Deserialize)]
struct CachedCheck {
    checked_at: u64,
    release: Option<Release>,
}

fn cache_path() -> PathBuf {
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
        .unwrap_or_else(|| PathBuf::from("/tmp"));
    cache.join("refect/update-check")
}

pub(crate) fn cached() -> Option<State> {
    let text = std::fs::read_to_string(cache_path()).ok()?;
    let cache: CachedCheck = serde_json::from_str(&text).ok()?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    if now.saturating_sub(cache.checked_at) >= CHECK_INTERVAL_SECS { return None; }
    Some(match cache.release {
        Some(release) if is_newer(&release.version, env!("CARGO_PKG_VERSION")) => State::Available(release),
        _ => State::Current,
    })
}

pub(crate) fn cache_success(result: &Option<Release>) {
    let path = cache_path();
    if let Some(parent) = path.parent() { let _ = std::fs::create_dir_all(parent); }
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|duration| duration.as_secs()).unwrap_or(0);
    if let Ok(text) = serde_json::to_string(&CachedCheck { checked_at: now, release: result.clone() }) {
        let _ = std::fs::write(path, text);
    }
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub(crate) struct Release {
    pub version: String,
    pub notes: String,
    pub asset_url: String,
    pub digest: String,
}

#[derive(Clone, Debug, Default)]
pub(crate) enum State {
    #[default]
    Idle,
    Checking,
    Current,
    Available(Release),
    Installing(String),
    Installed(String),
    Error(String),
}

impl State {
    pub fn available_version(&self) -> Option<&str> {
        match self {
            Self::Available(release) => Some(&release.version),
            _ => None,
        }
    }

    pub fn message(&self) -> String {
        match self {
            Self::Idle => "Check GitHub for the latest Refect release.".into(),
            Self::Checking => "Checking GitHub Releases…".into(),
            Self::Current => "Refect is up to date.".into(),
            Self::Available(release) => format!("Version {} is ready to install.", release.version),
            Self::Installing(version) => format!("Downloading and verifying {version}…"),
            Self::Installed(version) => format!("Version {version} installed. Quit and reopen Refect to finish the update."),
            Self::Error(error) => format!("Update check failed: {error}"),
        }
    }
}

pub(crate) fn asset_name() -> Option<String> {
    if std::env::consts::OS != "linux" {
        return None;
    }
    match std::env::consts::ARCH {
        "x86_64" => Some("refect-linux-x86_64".into()),
        "aarch64" => Some("refect-linux-aarch64".into()),
        _ => None,
    }
}

pub(crate) fn check() -> Result<Option<Release>, String> {
    let response = ureq::get(LATEST_RELEASE)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", concat!("Refect/", env!("CARGO_PKG_VERSION")))
        .call()
        .map_err(|error| format!("could not query GitHub Releases: {error}"))?;
    let mut text = String::new();
    response
        .into_body()
        .into_reader()
        .take(MAX_RELEASE_JSON as u64 + 1)
        .read_to_string(&mut text)
        .map_err(|error| format!("could not read release info: {error}"))?;
    if text.len() > MAX_RELEASE_JSON {
        return Err("release metadata is unexpectedly large".into());
    }
    let value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|error| format!("GitHub returned invalid release metadata: {error}"))?;
    let version = value
        .get("tag_name")
        .and_then(serde_json::Value::as_str)
        .ok_or("latest release has no version tag")?
        .trim_start_matches('v')
        .to_string();
    if !is_newer(&version, env!("CARGO_PKG_VERSION")) {
        return Ok(None);
    }
    let notes = value.get("body").and_then(serde_json::Value::as_str).unwrap_or("").to_string();
    let name = asset_name().ok_or_else(|| format!("automatic updates are not packaged for {}-{} yet", std::env::consts::OS, std::env::consts::ARCH))?;
    let assets = value.get("assets").and_then(serde_json::Value::as_array).ok_or("release has no assets")?;
    let asset = assets.iter().find(|asset| asset.get("name").and_then(serde_json::Value::as_str) == Some(&name))
        .ok_or_else(|| format!("release {version} has no {name} update package"))?;
    let asset_url = asset.get("browser_download_url").and_then(serde_json::Value::as_str)
        .ok_or("update package has no download URL")?.to_string();
    if !asset_url.starts_with("https://github.com/wixisse/refect/releases/download/") {
        return Err("update package URL is outside the Refect GitHub Releases domain".into());
    }
    let digest = asset.get("digest").and_then(serde_json::Value::as_str)
        .and_then(|digest| digest.strip_prefix("sha256:"))
        .ok_or("release package has no GitHub SHA-256 digest")?.to_string();
    if digest.len() != 64 || !digest.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("release package SHA-256 digest is malformed".into());
    }
    Ok(Some(Release { version, notes, asset_url, digest: digest.to_ascii_lowercase() }))
}

fn is_newer(candidate: &str, current: &str) -> bool {
    fn parts(version: &str) -> Option<Vec<u64>> {
        version.split('.').map(|part| part.parse().ok()).collect()
    }
    match (parts(candidate), parts(current)) {
        (Some(candidate), Some(current)) => {
            let count = candidate.len().max(current.len());
            (0..count).map(|i| *candidate.get(i).unwrap_or(&0)).cmp(
                (0..count).map(|i| *current.get(i).unwrap_or(&0)),
            ).is_gt()
        }
        _ => false,
    }
}

pub(crate) fn install(release: &Release) -> Result<(), String> {
    let response = ureq::get(&release.asset_url)
        .header("User-Agent", concat!("Refect/", env!("CARGO_PKG_VERSION")))
        .call()
        .map_err(|error| format!("download failed: {error}"))?;
    let mut bytes = Vec::new();
    response
        .into_body()
        .into_reader()
        .take(MAX_BINARY_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("could not read update: {error}"))?;
    if bytes.is_empty() || bytes.len() > MAX_BINARY_BYTES {
        return Err("update package has an invalid size".into());
    }
    let actual = format!("{:x}", Sha256::digest(&bytes));
    if actual != release.digest {
        return Err("downloaded update failed its SHA-256 integrity check".into());
    }

    let executable = std::env::current_exe().map_err(|error| format!("could not locate Refect: {error}"))?;
    let parent = executable.parent().ok_or("Refect executable has no parent folder")?;
    let temp: PathBuf = parent.join(format!(".refect-update-{}.tmp", std::process::id()));
    let result = (|| {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&temp)
            .map_err(|error| format!("cannot write beside the installed app: {error}"))?;
        file.write_all(&bytes).map_err(|error| format!("could not stage update: {error}"))?;
        file.sync_all().map_err(|error| format!("could not flush update: {error}"))?;
        let old_mode = std::fs::metadata(&executable).map_err(|error| format!("could not read app permissions: {error}"))?.permissions();
        std::fs::set_permissions(&temp, old_mode).map_err(|error| format!("could not set app permissions: {error}"))?;
        std::fs::rename(&temp, &executable).map_err(|error| format!("could not replace installed app: {error}"))?;
        if let Ok(dir) = std::fs::File::open(parent) { let _ = dir.sync_all(); }
        Ok(())
    })();
    if result.is_err() { let _ = std::fs::remove_file(&temp); }
    result
}

