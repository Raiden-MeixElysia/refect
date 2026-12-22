//! System audio discovery and per-app control through PipeWire's PulseAudio compatibility
//! layer (pactl). Kept separate from the real-time engine so the UI can poll and drive it
//! without locking the audio thread.

use crate::SINK_NAME;
use serde_json::Value;
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;

pub const REFECT_PLAYBACK_NODE: &str = "refect-playback";

/// A physical or Bluetooth output the equalized stream can play into.
#[derive(Clone, Debug, PartialEq)]
pub struct OutputDevice {
    pub name: String,
    pub label: String,
    pub detail: String,
    pub running: bool,
}

/// One application audio stream (a PulseAudio sink-input) that can be muted or turned down.
#[derive(Clone, Debug, PartialEq)]
pub struct AppStream {
    pub id: u32,
    pub name: String,
    pub detail: String,
    /// Average channel volume, 1.0 = 100%.
    pub volume: f32,
    pub mute: bool,
    pub sink: String,
}

/// One consistent look at outputs, apps and where Refect's playback stream currently sits.
#[derive(Clone, Debug, PartialEq)]
pub struct Snapshot {
    pub outputs: Vec<OutputDevice>,
    pub apps: Vec<AppStream>,
    pub playback_sink: Option<String>,
    /// The system default sink read before Refect re-pointed it at its own sink.
    pub default_sink: String,
}

static CHANGES: OnceLock<Arc<AtomicU64>> = OnceLock::new();

/// Listen for PipeWire/Pulse server events (device hotplug, card profiles, sinks, app streams)
/// in the background and bump a generation counter whenever anything changes. A UI poll can
/// compare the counter to refresh immediately instead of waiting for a periodic rescan.
pub fn change_watcher() -> Arc<AtomicU64> {
    CHANGES
        .get_or_init(|| {
            let generation = Arc::new(AtomicU64::new(1));
            let g = generation.clone();
            let _ = thread::Builder::new().name("refect-audio-watch".into()).spawn(move || loop {
                let spawned = Command::new("pactl")
                    .arg("subscribe")
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .spawn();
                let Ok(mut child) = spawned else {
                    thread::sleep(Duration::from_secs(1));
                    continue;
                };
                if let Some(stdout) = child.stdout.take() {
                    for line in BufReader::new(stdout).lines() {
                        if line.is_err() {
                            break;
                        }
                        g.fetch_add(1, Ordering::Relaxed);
                    }
                }
                let _ = child.kill();
                let _ = child.wait();
                thread::sleep(Duration::from_millis(500));
            });
            generation
        })
        .clone()
}

pub fn pactl(args: &[&str]) -> Result<String, String> {
    let out = Command::new("pactl").args(args).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

fn pactl_json(args: &[&str]) -> Result<Value, String> {
    let mut full = vec!["-f", "json"];
    full.extend_from_slice(args);
    let text = pactl(&full)?;
    serde_json::from_str(&text).map_err(|e| format!("pactl json: {e}"))
}

pub fn default_sink() -> String {
    pactl(&["get-default-sink"]).map(|s| s.trim().to_string()).unwrap_or_default()
}

pub fn set_default_sink(name: &str) -> Result<(), String> {
    pactl(&["set-default-sink", name]).map(|_| ())
}

/// Hardware outputs (ALSA, USB, Bluetooth), never virtual sinks like Refect or Sonus channels.
pub fn list_outputs() -> Vec<OutputDevice> {
    snapshot().outputs
}

fn is_hardware_output(name: &str, sink: &Value) -> bool {
    if name.is_empty() || name == crate::SINK_NAME || name.ends_with(".monitor") {
        return false;
    }
    let props = &sink["properties"];
    let class = props["device.class"].as_str().unwrap_or("");
    let factory = props["factory.name"].as_str().unwrap_or("");
    class == "sound"
        || factory.starts_with("api.alsa")
        || factory.starts_with("api.bluez")
        || name.starts_with("bluez_output.")
}

/// Skip phantom sinks for ports the hardware reports as "not available" (unplugged HDMI/DP,
/// absent headphone jack). "availability unknown" (for example a built-in speaker) stays usable.
fn output_available(sink: &Value) -> bool {
    let active = sink["active_port"].as_str().unwrap_or("");
    let Some(ports) = sink["ports"].as_array() else {
        return true;
    };
    let relevant: Vec<&Value> = ports
        .iter()
        .filter(|p| active.is_empty() || p["name"].as_str() == Some(active))
        .collect();
    if relevant.is_empty() {
        return true;
    }
    relevant
        .iter()
        .any(|p| p["availability"].as_str() != Some("not available"))
}

fn output_label(name: &str, description: &str) -> String {
    if let Some((_, tail)) = name.split_once("HiFi__") {
        let tail = tail.trim_end_matches("__sink").trim_end_matches(" sink");
        let words: Vec<String> = tail
            .split("__")
            .filter(|w| !w.is_empty())
            .map(|w| {
                if w == "Speaker" {
                    "Built-in Speaker".to_string()
                } else if let Some(rest) = w.strip_prefix("HDMI") {
                    if rest.is_empty() { "HDMI".to_string() } else { format!("HDMI {rest}") }
                } else {
                    w.replace('_', " ")
                }
            })
            .collect();
        if !words.is_empty() {
            return words.join(" ");
        }
    }
    let d = description.trim();
    if d.is_empty() { name.to_string() } else { d.to_string() }
}

fn clean_app_name(raw: &str) -> String {
    let raw = raw.trim();
    if let Some(inner) = raw
        .strip_prefix("PipeWire ALSA [")
        .and_then(|s| s.strip_suffix(']'))
    {
        return inner.to_string();
    }
    if let Some(inner) = raw
        .strip_prefix("ALSA plug-in [")
        .and_then(|s| s.strip_suffix(']'))
    {
        return inner.to_string();
    }
    raw.to_string()
}

/// Real application streams currently connected. Internal virtual channel endpoints (Sonus)
/// and Refect's own playback/capture streams are skipped.
pub fn list_apps() -> Vec<AppStream> {
    snapshot().apps
}

/// Query sinks and app streams in one pass. Returns hardware outputs, real app streams, and
/// the hardware sink Refect's own playback stream currently plays into (if any).
pub fn snapshot() -> Snapshot {
    let sinks = pactl_json(&["list", "sinks"]).ok();
    let inputs = pactl_json(&["list", "sink-inputs"]).ok();

    let mut sink_names: HashMap<u32, String> = HashMap::new();
    let mut outputs = Vec::new();
    if let Some(Value::Array(sinks)) = sinks.as_ref() {
        for sink in sinks {
            let Some(name) = sink["name"].as_str() else { continue };
            if let Some(index) = sink["index"].as_u64() {
                sink_names.insert(index as u32, name.to_string());
            }
            if !is_hardware_output(name, sink) || !output_available(sink) {
                continue;
            }
            let description = sink["description"].as_str().unwrap_or("").trim();
            let state = sink["state"].as_str().unwrap_or("");
            outputs.push(OutputDevice {
                name: name.to_string(),
                label: output_label(name, description),
                detail: description.to_string(),
                running: state.eq_ignore_ascii_case("RUNNING"),
            });
        }
    }

    let mut apps = Vec::new();
    let mut playback_sink = None;
    if let Some(Value::Array(inputs)) = inputs.as_ref() {
        for item in inputs {
            let props = &item["properties"];
            let node = props["node.name"].as_str().unwrap_or("");
            if node == REFECT_PLAYBACK_NODE {
                playback_sink = item["sink"]
                    .as_u64()
                    .and_then(|v| sink_names.get(&(v as u32)).cloned());
                continue;
            }
            if node.starts_with("output.sonusdeck") {
                continue;
            }
            let raw_name = props["application.name"]
                .as_str()
                .or_else(|| props["application.process.binary"].as_str())
                .unwrap_or("");
            if raw_name.trim().is_empty() {
                continue;
            }
            let name = clean_app_name(raw_name);
            if name.is_empty() {
                continue;
            }
            let media = props["media.name"].as_str().unwrap_or("");
            let detail = if media.is_empty()
                || media.eq_ignore_ascii_case("ALSA Playback")
                || media.eq_ignore_ascii_case(&name)
            {
                String::new()
            } else {
                media.to_string()
            };
            let volume = volume_of(&item["volume"]);
            let mute = item["mute"].as_bool().unwrap_or(false);
            let Some(id) = item["index"].as_u64().map(|v| v as u32) else { continue };
            let sink = item["sink"]
                .as_u64()
                .and_then(|v| sink_names.get(&(v as u32)).cloned())
                .unwrap_or_default();
            apps.push(AppStream { id, name, detail, volume, mute, sink });
        }
    }
    apps.sort_by_key(|a| a.id);
    Snapshot { outputs, apps, playback_sink, default_sink: String::new() }
}

/// Background maintenance pass: read the snapshot, capture the default sink the user chose,
/// keep Refect as the system default so new app streams are equalized, and move stray app
/// streams onto Refect's sink. Runs off the UI thread so the PulseAudio CLI never stalls a frame.
pub fn sync_snapshot() -> Snapshot {
    let default_before = default_sink();
    let mut snap = snapshot();
    if !default_before.is_empty() && default_before != SINK_NAME {
        let _ = set_default_sink(SINK_NAME);
    }
    let stray: Vec<u32> = snap
        .apps
        .iter()
        .filter(|a| a.sink != SINK_NAME)
        .map(|a| a.id)
        .collect();
    if !stray.is_empty() {
        let mut moved = false;
        for id in stray {
            if move_sink_input(id, SINK_NAME).is_ok() {
                moved = true;
            }
        }
        if moved {
            snap = snapshot();
        }
    }
    snap.default_sink = default_before;
    snap
}

fn volume_of(volume: &Value) -> f32 {
    let Some(channels) = volume.as_object() else { return 1.0 };
    let mut sum = 0.0;
    let mut count = 0.0;
    for ch in channels.values() {
        if let Some(v) = ch["value"].as_f64() {
            sum += v / 65536.0;
            count += 1.0;
        }
    }
    if count == 0.0 { 1.0 } else { (sum / count) as f32 }
}

pub fn set_app_volume(id: u32, volume: f32) -> Result<(), String> {
    let pct = (volume.clamp(0.0, 1.0) * 100.0).round() as i32;
    pactl(&["set-sink-input-volume", &id.to_string(), &format!("{pct}%")]).map(|_| ())
}

pub fn set_app_mute(id: u32, mute: bool) -> Result<(), String> {
    pactl(&["set-sink-input-mute", &id.to_string(), if mute { "1" } else { "0" }]).map(|_| ())
}

pub fn move_sink_input(id: u32, sink: &str) -> Result<(), String> {
    pactl(&["move-sink-input", &id.to_string(), sink]).map(|_| ())
}

pub fn playback_input_id() -> Option<u32> {
    let Ok(Value::Array(inputs)) = pactl_json(&["list", "sink-inputs"]) else {
        return None;
    };
    inputs.iter().find_map(|item| {
        let node = item["properties"]["node.name"].as_str().unwrap_or("");
        (node == REFECT_PLAYBACK_NODE).then(|| item["index"].as_u64().map(|v| v as u32)).flatten()
    })
}

/// Move Refect's playback stream to another hardware output.
pub fn move_playback_to(sink: &str) -> Result<(), String> {
    let id = playback_input_id().ok_or_else(|| "Refect playback stream is not ready".to_string())?;
    move_sink_input(id, sink)
}

/// Route every real app stream to Refect so it passes through the equalizer.
pub fn route_apps_to_refect() -> usize {
    let mut moved = 0;
    for app in list_apps() {
        if app.sink != crate::SINK_NAME && move_sink_input(app.id, crate::SINK_NAME).is_ok() {
            moved += 1;
        }
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_labels_are_short_for_ucm_devices() {
        assert_eq!(
            output_label(
                "alsa_output.pci-0000_00_1f.3-platform-skl_hda_dsp_generic.HiFi__Speaker__sink",
                "Cannon Point-LP High Definition Audio Controller Speaker",
            ),
            "Built-in Speaker"
        );
        assert_eq!(
            output_label(
                "alsa_output.pci-0000_00_1f.3-platform-skl_hda_dsp_generic.HiFi__HDMI2__sink",
                "HDMI 2",
            ),
            "HDMI 2"
        );
        assert_eq!(output_label("bluez_output.AA_BB.1", "WH-1000XM5"), "WH-1000XM5");
    }

    #[test]
    fn unavailable_ports_are_not_offered_as_outputs() {
        let hdmi = serde_json::json!({
            "active_port": "[Out] HDMI3",
            "ports": [{ "name": "[Out] HDMI3", "availability": "not available" }]
        });
        let speaker = serde_json::json!({
            "active_port": "[Out] Speaker",
            "ports": [{ "name": "[Out] Speaker", "availability": "availability unknown" }]
        });
        let headset = serde_json::json!({
            "active_port": "[Out] Headphones",
            "ports": [{ "name": "[Out] Headphones", "availability": "available" }]
        });
        let bluetooth = serde_json::json!({ "active_port": null, "ports": [] });
        assert!(!output_available(&hdmi));
        assert!(output_available(&speaker));
        assert!(output_available(&headset));
        assert!(output_available(&bluetooth));
    }

    #[test]
    fn alsa_app_names_are_simplified() {
        assert_eq!(clean_app_name("PipeWire ALSA [cliamp]"), "cliamp");
        assert_eq!(clean_app_name("Firefox"), "Firefox");
    }
}
