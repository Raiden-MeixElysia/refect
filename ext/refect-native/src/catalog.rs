//! The online preset catalog: its index, kept between runs, and the profiles it lists.

use crate::running;
use nsh_core::element::blocking;
use nsh_core::prelude::*;
use refect_core::paths::{cache_dir, write_atomic};
use refect_core::presets::{autoeq_entries, check_catalog_id, normalize};
use refect_dsp::Preset;
use refect_dsp::preset::parse_any;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::HashSet;
use std::io::ErrorKind;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

const ONLINE: &str = "https://raw.githubusercontent.com/wixisse/refect/main/catalog/opra";
const LARGEST: u64 = 32 * 1024 * 1024;
const PATIENCE: Duration = Duration::from_secs(30);

/// One preset the catalog offers.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub creator: String,
    pub details: String,
    #[serde(skip_serializing)]
    path: String,
}

impl Profile {
    /// Whether the name, which starts with the brand and product, or the measurement contains `query` in lower case.
    fn matches(&self, query: &str) -> bool {
        [&self.name, &self.creator, &self.details].iter().any(|text| text.to_lowercase().contains(query))
    }
}

#[derive(Deserialize)]
struct Index {
    entries: Vec<Profile>,
}

/// Reads an index whose every profile can be told from the others.
fn read_index(text: &str) -> Result<Index, String> {
    let index: Index = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let mut ids = HashSet::new();
    for Profile { id, .. } in &index.entries {
        check_catalog_id(id)?;
        if !ids.insert(id) {
            return Err(format!("duplicate preset id {id}"));
        }
    }
    Ok(index)
}

/// The profiles, and why they may be out of date or load slowly next time.
#[derive(Debug)]
pub struct Loaded {
    pub profiles: Vec<Profile>,
    pub warning: Option<String>,
}

/// Where the catalog is, and where its index is kept.
#[derive(Clone)]
pub struct Source {
    pub base: String,
    pub cache: PathBuf,
}

impl Source {
    fn online() -> Result<Source, String> {
        Ok(Source { base: ONLINE.into(), cache: cache_dir()?.join("catalog-index.json") })
    }

    fn fetch(&self, path: &str) -> Result<String, String> {
        let agent = ureq::Agent::new_with_config(ureq::Agent::config_builder().timeout_global(Some(PATIENCE)).build());
        let mut response = agent.get(format!("{}/{path}", self.base)).call().map_err(|e| e.to_string())?;
        response.body_mut().with_config().limit(LARGEST).read_to_string().map_err(|e| e.to_string())
    }

    /// Downloads the index; one that cannot be used leaves the last good one in place, and is replaced by it here.
    pub fn load(&self) -> Result<Loaded, String> {
        let problem = match self.fetch("index.json") {
            Ok(text) => match read_index(&text) {
                Ok(index) => {
                    let unsaved = write_atomic(&self.cache, &text).err();
                    let warning = unsaved.map(|cause| format!("Loaded preset catalog, but could not save cache: {cause}."));
                    return Ok(Loaded { profiles: index.entries, warning });
                }
                Err(cause) => (cause.clone(), format!("Invalid preset catalog: {cause}.")),
            },
            Err(cause) => (cause.clone(), format!("Could not download preset catalog: {cause}.")),
        };
        let (cause, error) = problem;
        let kept = match std::fs::read_to_string(&self.cache) {
            Ok(text) => read_index(&text),
            Err(e) if e.kind() == ErrorKind::NotFound => return Err(error),
            Err(e) => Err(e.to_string()),
        };
        match kept {
            Ok(index) => {
                let warning = format!("Could not refresh preset catalog; showing cached copy: {cause}.");
                Ok(Loaded { profiles: index.entries, warning: Some(warning) })
            }
            Err(unread) => {
                eprintln!("refect: could not read {}: {unread}", self.cache.display());
                Err(error)
            }
        }
    }

    /// Downloads one profile under the name the catalog gives it.
    pub fn download(&self, profile: &Profile) -> Result<Preset, String> {
        let name = &profile.name;
        let text = self.fetch(&profile.path).map_err(|cause| format!("Could not download preset {name}: {cause}."))?;
        let preset = parse_any(&text, name).map_err(|cause| format!("Invalid preset {name}: {cause}."))?;
        Ok(normalize(Preset { name: name.clone(), ..preset }))
    }
}

/// How many profiles match `query`, and the first `limit` of them.
pub fn search<'a>(profiles: &'a [Profile], query: &str, limit: usize) -> (usize, Vec<&'a Profile>) {
    let query = query.trim().to_lowercase();
    let hits: Vec<&Profile> = profiles.iter().filter(|profile| profile.matches(&query)).collect();
    (hits.len(), hits.into_iter().take(limit).collect())
}

static PROFILES: Mutex<Option<Arc<Vec<Profile>>>> = Mutex::new(None);

fn profiles() -> MutexGuard<'static, Option<Arc<Vec<Profile>>>> {
    PROFILES.lock().unwrap_or_else(PoisonError::into_inner)
}

fn install(id: &str) -> Result<String, String> {
    let known = profiles().clone().ok_or("the catalog has not loaded")?;
    let profile = known.iter().find(|profile| profile.id == id).ok_or_else(|| format!("no catalog preset with id {id}"))?;
    let preset = Source::online()?.download(profile)?;
    let command = json!({"cmd": "add", "id": id, "preset": preset}).to_string();
    let ask = running().as_ref().map(|running| running.ask(command)).ok_or("the session has not started")?;
    Ok(ask())
}

/// The presets that can be installed: those Refect comes with, and the community's.
#[module]
pub struct Catalog;

#[module]
impl Catalog {
    /// The names of the presets Refect comes with.
    pub fn bundled() -> Vec<String> {
        autoeq_entries().into_iter().map(|entry| entry.preset.name).collect()
    }

    /// Loads the index; gives what the user should know about it, or nothing.
    pub async fn load() -> Result<String, String> {
        let loaded = blocking(|| Source::online()?.load()).await.map_err(|e| e.to_string())??;
        *profiles() = Some(Arc::new(loaded.profiles));
        Ok(loaded.warning.unwrap_or_default())
    }

    /// How many profiles match, and the first `limit` of them, in JSON.
    pub fn search(query: String, limit: f64) -> String {
        let known = profiles().clone().unwrap_or_default();
        let (total, shown) = search(&known, &query, limit as usize);
        json!({"total": total, "profiles": shown}).to_string()
    }

    /// Downloads a profile into My presets and answers as the session does.
    pub async fn install(id: String) -> Result<String, String> {
        blocking(move || install(&id)).await.map_err(|e| e.to_string())?
    }
}
