//! Local control channel for `refect-cli`: a line-delimited JSON request/response socket in
//! the user's runtime directory, served on the UI thread from `poll` so every command uses the
//! same state and engine handle as the window.

use crate::presets::{self, Group};
use crate::{Refect, STATE_ERROR, STATE_RUNNING, STATE_STARTING};
use refect_dsp::BandKind;
use refect_audio::SINK_NAME;
use rune::Tx;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::thread;
use std::time::Duration;

pub struct Request {
    pub cmd: Value,
    pub reply: Sender<Value>,
}

fn uid() -> String {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find_map(|l| l.strip_prefix("Uid:"))
                .and_then(|rest| rest.split_whitespace().next().map(str::to_string))
        })
        .unwrap_or_else(|| "0".into())
}

/// `$XDG_RUNTIME_DIR/refect.sock`, or a per-user path in /tmp when the runtime dir is unset.
pub fn socket_path() -> PathBuf {
    match std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()) {
        Some(dir) => PathBuf::from(dir).join("refect.sock"),
        None => std::env::temp_dir().join(format!("refect-{}.sock", uid())),
    }
}

/// Bind the control socket and return the request queue drained by `serve`. Returns None when
/// another Refect instance already answers on the socket.
pub fn start() -> Option<Receiver<Request>> {
    let path = socket_path();
    if UnixStream::connect(&path).is_ok() {
        return None;
    }
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).ok()?;
    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    let (tx, rx) = mpsc::channel();
    thread::Builder::new()
        .name("refect-ctl".into())
        .spawn(move || {
            for stream in listener.incoming() {
                let Ok(stream) = stream else { break };
                let tx = tx.clone();
                let _ = thread::Builder::new()
                    .name("refect-ctl-client".into())
                    .spawn(move || handle_conn(stream, tx));
            }
        })
        .ok()?;
    Some(rx)
}

fn error_value(message: impl Into<String>) -> Value {
    json!({"ok": false, "error": message.into()})
}

fn handle_conn(mut stream: UnixStream, tx: Sender<Request>) {
    let Ok(clone) = stream.try_clone() else { return };
    let mut reader = BufReader::new(clone);
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let response = match serde_json::from_str::<Value>(&line) {
        Ok(cmd) => {
            let (reply, wait) = mpsc::channel();
            if tx.send(Request { cmd, reply }).is_err() {
                error_value("Refect is shutting down")
            } else {
                wait.recv_timeout(Duration::from_secs(2))
                    .unwrap_or_else(|_| error_value("Refect did not answer in time"))
            }
        }
        Err(e) => error_value(format!("invalid request: {e}")),
    };
    let _ = stream.write_all(response.to_string().as_bytes());
    let _ = stream.write_all(b"\n");
    let _ = stream.flush();
}

/// Answer every queued CLI/plugin request. Runs on the UI thread inside `poll`.
pub fn serve(s: &mut Refect, tx: &mut Tx) -> bool {
    let Some(rx) = s.ctl.take() else { return false };
    let mut answered = false;
    loop {
        match rx.try_recv() {
            Ok(req) => {
                let response = handle(s, req.cmd, tx);
                let _ = req.reply.send(response);
                answered = true;
            }
            Err(TryRecvError::Empty) => break,
            Err(TryRecvError::Disconnected) => break,
        }
    }
    s.ctl = Some(rx);
    answered
}

fn ok(data: Value) -> Value {
    json!({"ok": true, "data": data})
}

fn engine_name(state: u32) -> &'static str {
    match state {
        STATE_RUNNING => "running",
        STATE_STARTING => "starting",
        STATE_ERROR => "error",
        _ => "disabled",
    }
}

fn kind_key(kind: BandKind) -> &'static str {
    match kind {
        BandKind::Off => "off",
        BandKind::Peaking => "bell",
        BandKind::LowShelf => "lo-shelf",
        BandKind::HighShelf => "hi-shelf",
        BandKind::LowPass => "lo-pass",
        BandKind::HighPass => "hi-pass",
        BandKind::BandPass => "bandpass",
        BandKind::Notch => "notch",
        BandKind::AllPass => "allpass",
    }
}

pub fn status_data(s: &Refect) -> Value {
    let selected_output = if !s.output.is_empty() { s.output.as_str() } else { s.device.as_str() };
    let output_label = s
        .outputs
        .iter()
        .find(|o| o.name == selected_output)
        .map(|o| o.label.clone())
        .unwrap_or_else(|| selected_output.to_string());
    let group = s
        .current
        .and_then(|i| s.entries.get(i))
        .map(|e| e.group.title())
        .unwrap_or("Custom");
    let bands: Vec<Value> = s
        .preset
        .bands
        .iter()
        .enumerate()
        .map(|(i, b)| {
            json!({
                "index": i + 1,
                "freq": b.freq,
                "gain": b.gain,
                "q": b.q,
                "kind": b.kind.label(),
                "kind_key": kind_key(b.kind),
                "on": b.kind != BandKind::Off,
            })
        })
        .collect();
    let outputs: Vec<Value> = s
        .outputs
        .iter()
        .enumerate()
        .map(|(i, o)| {
            json!({
                "index": i + 1,
                "name": o.name,
                "label": o.label,
                "detail": o.detail,
                "running": o.running,
                "selected": o.name == selected_output,
            })
        })
        .collect();
    let apps: Vec<Value> = s
        .apps
        .iter()
        .map(|a| {
            json!({
                "id": a.id,
                "name": a.name,
                "detail": a.detail,
                "volume": a.volume,
                "mute": a.mute,
                "sink": a.sink,
                "routed": a.sink == SINK_NAME,
            })
        })
        .collect();
    let library: Vec<Value> = s
        .entries
        .iter()
        .enumerate()
        .filter(|(_, e)| s.is_installed(e))
        .map(|(i, e)| {
            json!({
                "index": i,
                "name": e.preset.name,
                "group": e.group.title(),
                "group_key": e.group.key(),
                "active": s.current == Some(i),
                "modified": s.is_entry_modified(i),
            })
        })
        .collect();
    json!({
        "engine": engine_name(s.state),
        "error": s.error,
        "underruns": s.underruns,
        "bypass": s.bypass,
        "auto_preamp": s.auto_preamp,
        "autoload": s.autoload,
        "auto_output": s.auto_output,
        "preset_list": {
            "filter": s.preset_filter.key(),
            "sort": s.preset_sort.key(),
            "compact": s.preset_compact,
        },
        "output": selected_output,
        "output_label": output_label,
        "preset": {
            "name": s.preset.name,
            "group": group,
            "current": s.current,
            "modified": s.is_modified(),
            "preamp": s.preset.preamp,
            "bands": bands,
        },
        "outputs": outputs,
        "apps": apps,
        "library": library,
        "appearance": crate::view::appearance_data(s),
    })
}

fn find_preset_index(s: &Refect, query: &str) -> Result<usize, String> {
    let q = query.trim();
    if q.is_empty() {
        return Err("preset name is required".into());
    }
    if let Some(i) = s
        .entries
        .iter()
        .position(|e| s.is_installed(e) && e.preset.name.eq_ignore_ascii_case(q))
    {
        return Ok(i);
    }
    let needle = q.to_lowercase();
    let hits: Vec<usize> = s
        .entries
        .iter()
        .enumerate()
        .filter(|(_, e)| s.is_installed(e) && e.preset.name.to_lowercase().contains(&needle))
        .map(|(i, _)| i)
        .collect();
    match hits.len() {
        1 => Ok(hits[0]),
        0 => {
            if s.entries.iter().any(|e| e.preset.name.to_lowercase().contains(&needle)) {
                Err(format!("preset \"{q}\" is not installed; run `refect-cli install \"{q}\"` first"))
            } else {
                Err(format!("no preset matching \"{q}\""))
            }
        }
        _ => {
            let names: Vec<&str> = hits.iter().take(6).map(|i| s.entries[*i].preset.name.as_str()).collect();
            Err(format!("ambiguous preset \"{q}\": {}", names.join(", ")))
        }
    }
}

fn find_catalog_index(s: &Refect, query: &str) -> Result<usize, String> {
    let q = query.trim();
    if q.is_empty() {
        return Err("preset name is required".into());
    }
    if let Some(i) = s
        .entries
        .iter()
        .position(|e| e.group == Group::AutoEq && e.preset.name.eq_ignore_ascii_case(q))
    {
        return Ok(i);
    }
    let needle = q.to_lowercase();
    let hits: Vec<usize> = s
        .entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.group == Group::AutoEq && e.preset.name.to_lowercase().contains(&needle))
        .map(|(i, _)| i)
        .collect();
    match hits.len() {
        1 => Ok(hits[0]),
        0 => Err(format!("no bundled preset matching \"{q}\"")),
        _ => {
            let names: Vec<&str> = hits.iter().take(6).map(|i| s.entries[*i].preset.name.as_str()).collect();
            Err(format!("ambiguous preset \"{q}\": {}", names.join(", ")))
        }
    }
}

pub fn handle(s: &mut Refect, cmd: Value, tx: &mut Tx) -> Value {
    let result: Result<Value, String> = (|| {
        match cmd.get("cmd").and_then(Value::as_str).unwrap_or("") {
            "ping" => Ok(json!({"pong": true})),
            "appearance" => Ok(crate::view::appearance_data(s)),
            "status" => Ok(status_data(s)),
            "catalog" => {
                let list: Vec<Value> = s
                    .entries
                    .iter()
                    .enumerate()
                    .filter(|(_, e)| e.group == Group::AutoEq)
                    .map(|(i, e)| {
                        json!({
                            "index": i,
                            "name": e.preset.name,
                            "installed": s.installed.contains(&e.preset.name),
                            "modified": s.is_entry_modified(i),
                        })
                    })
                    .collect();
                Ok(json!({"presets": list}))
            }
            "install" | "uninstall" | "remove" => {
                let name = cmd.get("name").and_then(Value::as_str).unwrap_or("");
                let i = find_catalog_index(s, name)?;
                let target = s.entries[i].preset.name.clone();
                let on = cmd.get("cmd").and_then(Value::as_str) == Some("install");
                s.set_installed(&target, on, tx);
                Ok(status_data(s))
            }
            "rescan" => {
                s.rescan(tx);
                Ok(status_data(s))
            }
            "select" => {
                let name = cmd.get("name").and_then(Value::as_str).unwrap_or("");
                let i = find_preset_index(s, name)?;
                s.select_preset(i, tx);
                Ok(status_data(s))
            }
            "bypass" => {
                match cmd.get("on").and_then(Value::as_bool) {
                    Some(on) => {
                        s.bypass = on;
                        if let Some(h) = &s.engine {
                            h.set_bypass(on);
                        }
                    }
                    None => s.toggle_bypass(),
                }
                tx.instant();
                Ok(status_data(s))
            }
            "auto-preamp" => {
                let wanted = cmd.get("on").and_then(Value::as_bool);
                if wanted.is_none() || wanted != Some(s.auto_preamp) {
                    s.toggle_auto_preamp(tx);
                }
                Ok(status_data(s))
            }
            "autoload" => {
                if cmd.get("clear").and_then(Value::as_bool) == Some(true) {
                    s.clear_autoload(tx);
                } else if cmd.get("off").and_then(Value::as_bool) == Some(true) {
                    s.unlink_current_output(tx);
                } else {
                    let query = cmd
                        .get("preset")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim();
                    if query.is_empty() {
                        return Err("preset name is required".into());
                    }
                    let name = if query.eq_ignore_ascii_case("flat") {
                        "Flat".to_string()
                    } else {
                        let i = find_preset_index(s, query)?;
                        s.entries[i].preset.name.clone()
                    };
                    let output = s.output.clone();
                    s.set_autoload(&output, Some(&name), tx);
                }
                Ok(status_data(s))
            }
            "reset" | "revert" => {
                let named = cmd
                    .get("name")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|n| !n.is_empty());
                if let Some(name) = named {
                    let i = find_preset_index(s, name)?;
                    s.revert_preset(i, tx);
                } else {
                    if s.current.is_none() {
                        return Err("no preset is selected to reset".into());
                    }
                    s.reset_preset(tx);
                }
                Ok(status_data(s))
            }
            "preamp" => {
                let db = cmd
                    .get("db")
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite())
                    .ok_or("preamp db must be a finite number")?;
                s.set_preamp(db as f32, tx);
                Ok(status_data(s))
            }
            "band" => {
                let index = cmd
                    .get("index")
                    .and_then(Value::as_u64)
                    .ok_or("band index (1-10) is required")? as usize;
                if index == 0 || index > s.preset.bands.len() {
                    return Err(format!("band index must be between 1 and {}", s.preset.bands.len()));
                }
                let freq = cmd.get("freq").and_then(Value::as_f64).map(|v| v as f32);
                let gain = cmd.get("gain").and_then(Value::as_f64).map(|v| v as f32);
                let q = cmd.get("q").and_then(Value::as_f64).map(|v| v as f32);
                let kind = match cmd.get("kind").and_then(Value::as_str) {
                    Some(k) => Some(BandKind::from_label(k).ok_or_else(|| format!("unknown filter type \"{k}\""))?),
                    None => None,
                };
                if freq.is_none() && gain.is_none() && q.is_none() && kind.is_none() {
                    return Err("give at least one of freq, gain, q or kind".into());
                }
                if freq.is_some_and(|v| !v.is_finite()) || gain.is_some_and(|v| !v.is_finite()) || q.is_some_and(|v| !v.is_finite()) {
                    return Err("band values must be finite numbers".into());
                }
                let i = index - 1;
                s.edit_band(i, tx, |b| {
                    if let Some(v) = freq { b.freq = v; }
                    if let Some(v) = gain { b.gain = v; }
                    if let Some(v) = q { b.q = v; }
                    if let Some(k) = kind { b.kind = k; }
                });
                Ok(status_data(s))
            }
            "save" => {
                let current_saved = s
                    .current
                    .and_then(|i| s.entries.get(i))
                    .filter(|e| e.group == Group::Saved);
                let given = cmd.get("name").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty());
                let name = match given {
                    Some(n) => n.to_string(),
                    None => current_saved
                        .map(|e| e.preset.name.clone())
                        .ok_or("a name is required to save a new preset")?,
                };
                if let Some(other) = s
                    .entries
                    .iter()
                    .find(|e| e.group != Group::Saved && e.preset.name.eq_ignore_ascii_case(&name))
                {
                    return Err(format!(
                        "a {} preset is already named \"{}\"; choose another name",
                        other.group.title(),
                        other.preset.name
                    ));
                }
                let mut preset = s.preset.clone();
                preset.name = name;
                let preset = presets::normalize(preset);
                presets::save_preset(&preset)?;
                s.entries = presets::load_library();
                let i = s
                    .entries
                    .iter()
                    .position(|e| e.group == Group::Saved && e.preset.name.eq_ignore_ascii_case(&preset.name))
                    .ok_or("saved preset was not found after rescanning")?;
                s.select_entry(i);
                tx.instant();
                Ok(status_data(s))
            }
            "auto-output" => {
                match cmd.get("on").and_then(Value::as_bool) {
                    Some(on) => s.set_auto_output(on, tx),
                    None => s.toggle_auto_output(tx),
                }
                Ok(status_data(s))
            }
            "output" => {
                if cmd.get("next").and_then(Value::as_bool) == Some(true) {
                    s.cycle_output(tx);
                    return Ok(status_data(s));
                }
                let query = cmd.get("name").and_then(Value::as_str).unwrap_or("").trim();
                if query.is_empty() {
                    return Err("output name is required".into());
                }
                let i = if let Some(i) = s.outputs.iter().position(|o| {
                    o.name.eq_ignore_ascii_case(query)
                        || o.label.eq_ignore_ascii_case(query)
                        || o.detail.eq_ignore_ascii_case(query)
                }) {
                    i
                } else if let Ok(n) = query.parse::<usize>() {
                    if n >= 1 && n <= s.outputs.len() { n - 1 } else { return Err(format!("no output numbered {n}")); }
                } else {
                    return Err(format!("no output matching \"{query}\""));
                };
                s.switch_output(i, tx)?;
                Ok(status_data(s))
            }
            "app-mute" => {
                let id = cmd
                    .get("id")
                    .and_then(Value::as_u64)
                    .ok_or("app stream id is required")? as u32;
                let index = s.apps.iter().position(|a| a.id == id).ok_or_else(|| format!("no app stream with id {id}"))?;
                let mute = cmd.get("mute").and_then(Value::as_bool).unwrap_or(!s.apps[index].mute);
                if s.engine.is_some() {
                    refect_audio::system::set_app_mute(id, mute)?;
                }
                s.apps[index].mute = mute;
                tx.instant();
                Ok(status_data(s))
            }
            "app-volume" => {
                let id = cmd
                    .get("id")
                    .and_then(Value::as_u64)
                    .ok_or("app stream id is required")? as u32;
                let volume = cmd
                    .get("volume")
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite())
                    .ok_or("volume must be a finite number between 0 and 1")?
                    .clamp(0.0, 1.0) as f32;
                let index = s.apps.iter().position(|a| a.id == id).ok_or_else(|| format!("no app stream with id {id}"))?;
                if s.engine.is_some() {
                    refect_audio::system::set_app_volume(id, volume)?;
                }
                s.apps[index].volume = volume;
                tx.instant();
                Ok(status_data(s))
            }
            other => Err(format!("unknown command \"{other}\"")),
        }
    })();
    match result {
        Ok(data) => ok(data),
        Err(e) => error_value(e),
    }
}
