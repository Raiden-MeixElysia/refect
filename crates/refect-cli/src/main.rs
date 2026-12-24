//! `refect-cli`: controls a running Refect over its local channel, and edits saved presets offline.

use refect_core::control;
use refect_core::instance::Instance;
use refect_core::presets::{self, Entry, Group};
use refect_core::settings::Settings;
use refect_dsp::preset::{parse_any, to_easyeffects};
use refect_dsp::{Band, BandKind, Preset, DEFAULT_Q};
use serde_json::{json, Value};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus};
use std::time::{Duration, Instant};

const HELP: &str = r#"Refect control and preset tool

Usage: refect-cli [--json] <command> [arguments]

Live control (talks to the running Refect):
  status                         Show engine, preset, bands, outputs and apps
  appearance                     Show the resolved palette, corners, font and text scale
  presets                        List installed presets (AutoEQ installed + My presets)
  catalog                        List bundled AutoEQ presets and whether each is installed
  install <name>                 Install a bundled AutoEQ preset into the app and plugin
  remove <name>                  Remove an installed AutoEQ preset from the app and plugin
  preset <name>                  Select an installed preset (case-insensitive; substring works)
  rescan                         Reload presets from disk
  bypass [on|off]                Toggle or set bypass
  reset [name]                   Discard edits to the current preset, or one named preset
  preamp <db>                    Set preamp gain (-24..24 dB)
  auto-preamp [on|off]           Trim preamp automatically to curve peak (min -24 dB)
  autoload [<preset>|off|clear]  Autoload a preset for the current output, turn off or clear
  band <1-10> [--freq Hz] [--gain dB] [--q Q] [--type kind]
                                 Edit one band (kinds: off bell lo-shelf hi-shelf
                                 lo-pass hi-pass bandpass notch allpass)
  outputs                        List hardware outputs
  output <name|label|index>      Switch equalized playback to an output
  output next                    Cycle to the next hardware output
  output auto [on|off]           Follow the system default output automatically
  apps                           List application audio streams
  app-mute <id> [on|off]         Mute/unmute (toggle without argument)
  app-volume <id> <percent>      Set an app's volume (0..100)
  save [name]                    Save the current working copy as a My preset
  open                           Launch Refect, or open its window if already running

Presets on disk (work offline; notify a running Refect to rescan):
  create <name> [--preamp dB] [--band freq,gain[,q[,kind]]]...
                                 Create a 10-band preset from scratch
  import <file> [name] [--select] Import AutoEQ text, EasyEffects JSON or Refect JSON
  delete <name>                  Delete one of your saved presets
  show <name>                    Print a preset as JSON
  export <name> <file> [--raw]   Export as EasyEffects JSON (or raw Refect JSON)

Add --json anywhere for machine-readable output: {"ok":true,"data":...} or
{"ok":false,"error":"..."}.
"#;

fn rpc(cmd: Value) -> Result<Value, String> {
    let response = control::request(&cmd.to_string(), control::ANSWER_TIMEOUT).map_err(|e| match e.kind() {
        ErrorKind::NotFound | ErrorKind::ConnectionRefused => {
            "Refect is not running. Start it with `refect-cli open` or launch Refect.".to_string()
        }
        ErrorKind::TimedOut => {
            "Refect did not reply in time. The command may still take effect; run refect-cli status before retrying.".to_string()
        }
        _ => e.to_string(),
    })?;
    let value: Value = serde_json::from_str(&response).map_err(|e| format!("bad response from Refect: {e}"))?;
    if value.get("ok").and_then(Value::as_bool) == Some(true) {
        Ok(value.get("data").cloned().unwrap_or(Value::Null))
    } else {
        Err(value
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("Refect rejected the request")
            .to_string())
    }
}

/// The process id of the running Refect, asked before `deadline`; nothing when none listens.
fn running_process(deadline: Instant) -> std::io::Result<Option<u64>> {
    let limit = control::ANSWER_TIMEOUT.min(deadline.saturating_duration_since(Instant::now()));
    match control::request(&json!({"cmd": "ping"}).to_string(), limit) {
        Ok(reply) => {
            let reply: Value = serde_json::from_str(&reply)?;
            match reply["data"]["pid"].as_u64() {
                None if reply["ok"] == true => Err(std::io::Error::other("running Refect is an older version whose reply has no pid")),
                None => Err(ErrorKind::InvalidData.into()),
                process => Ok(process),
            }
        }
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Write a line without panicking when the reader closes the pipe early (for example `| head`).
fn out(line: &str) {
    let mut stdout = std::io::stdout().lock();
    let _ = stdout.write_all(line.as_bytes());
    let _ = stdout.write_all(b"\n");
}

fn emit(json_mode: bool, result: Result<(Value, String), String>) -> ! {
    match result {
        Ok((data, human)) => {
            if json_mode {
                out(&json!({"ok": true, "data": data}).to_string());
            } else {
                out(&human);
            }
            std::process::exit(0);
        }
        Err(error) => {
            if json_mode {
                out(&json!({"ok": false, "error": error}).to_string());
            } else {
                eprintln!("error: {error}");
            }
            std::process::exit(1);
        }
    }
}

fn fmt_db(v: f64) -> String {
    if v >= 0.0 {
        format!("+{v:.1} dB")
    } else {
        format!("{v:.1} dB")
    }
}

fn fmt_freq(v: f64) -> String {
    if v >= 1000.0 {
        format!("{:.2} kHz", v / 1000.0)
    } else {
        format!("{:.0} Hz", v)
    }
}

fn status_summary(status: &Value) -> String {
    let preset = &status["preset"];
    let name = preset["name"].as_str().unwrap_or("Flat");
    let group = preset["group"].as_str().unwrap_or("Custom");
    let modified = if preset["modified"].as_bool().unwrap_or(false) { " (edited)" } else { "" };
    let bypass = if status["bypass"].as_bool().unwrap_or(false) { "on" } else { "off" };
    let auto_preamp = if status["auto_preamp"].as_bool().unwrap_or(false) { " · auto" } else { "" };
    let engine = status["engine"].as_str().unwrap_or("disabled");
    let label_for = |name: &str| {
        status["outputs"]
            .as_array()
            .and_then(|list| list.iter().find(|o| o["name"].as_str() == Some(name)))
            .and_then(|o| o["label"].as_str())
            .unwrap_or(name)
            .to_string()
    };
    let links: Vec<String> = status["autoload"]
        .as_object()
        .map(|m| {
            m.iter()
                .map(|(out, preset)| format!("{} → {}", label_for(out), preset.as_str().unwrap_or("?")))
                .collect()
        })
        .unwrap_or_default();
    let mut lines = vec![
        format!("Preset  {name} · {group}{modified}"),
        format!("Preamp  {}{auto_preamp}", fmt_db(preset["preamp"].as_f64().unwrap_or(0.0))),
        format!("Bypass  {bypass}"),
        format!("Engine  {engine}"),
        format!(
            "Output  {} ({}){}",
            status["output_label"].as_str().unwrap_or("?"),
            status["output"].as_str().unwrap_or("?"),
            if status["auto_output"].as_bool().unwrap_or(true) { " · auto" } else { "" }
        ),
    ];
    lines.push(format!(
        "Autoload  {}",
        if links.is_empty() { "none".to_string() } else { links.join(" · ") }
    ));
    if let Some(error) = status["error"].as_str() {
        lines.push(format!("Error   {error}"));
    }
    lines.join("\n")
}

fn css_hex(qml: &str) -> String {
    // The socket sends QML colours as #AARRGGBB; print the usual #rrggbb.
    if qml.len() == 9 && qml.starts_with('#') {
        format!("#{}", &qml[3..])
    } else {
        qml.to_string()
    }
}

fn appearance_summary(a: &Value) -> String {
    let c = &a["colors"];
    let dark = if a["dark"].as_bool().unwrap_or(true) { "dark" } else { "light" };
    let swatch = |key: &str| css_hex(c[key].as_str().unwrap_or("?"));
    format!(
        "Theme   {} ({dark})\nAccent  {} · {}\nCorner  {} ({:.2})\nFont    {} · text {} ({:.2})\nColors  bg {} · panel {} · raised {} · text {} · muted {} · accent {} · border {}\nDither  {} → {}",
        a["theme"].as_str().unwrap_or("?"),
        a["accent_choice"].as_str().unwrap_or("?"),
        swatch("accent"),
        a["corner"].as_str().unwrap_or("?"),
        a["corner_factor"].as_f64().unwrap_or(1.0),
        a["font"].as_str().unwrap_or("?"),
        a["text_size"].as_str().unwrap_or("?"),
        a["text_scale"].as_f64().unwrap_or(1.0),
        swatch("bg"),
        swatch("panel"),
        swatch("panel_hi"),
        swatch("text"),
        swatch("muted"),
        swatch("accent"),
        swatch("border"),
        swatch("bg"),
        swatch("dither"),
    )
}

fn status_detail(status: &Value) -> String {
    let mut out = status_summary(status);
    out.push_str("\n\nBands:");
    if let Some(bands) = status["preset"]["bands"].as_array() {
        for b in bands {
            let index = b["index"].as_u64().unwrap_or(0);
            let kind = b["kind"].as_str().unwrap_or("Off");
            let freq = b["freq"].as_f64().unwrap_or(0.0);
            let gain = b["gain"].as_f64().unwrap_or(0.0);
            let q = b["q"].as_f64().unwrap_or(0.0);
            let on = b["on"].as_bool().unwrap_or(false);
            let state = if on { "" } else { " (off)" };
            out.push_str(&format!(
                "\n  {:>2}  {:<8} {:>10}  {:>9}  Q {:.2}{}",
                index,
                kind,
                fmt_freq(freq),
                fmt_db(gain),
                q,
                state
            ));
        }
    }
    let outputs = status["outputs"].as_array().cloned().unwrap_or_default();
    out.push_str("\n\nOutputs:");
    for o in outputs {
        let selected = if o["selected"].as_bool().unwrap_or(false) { "*" } else { " " };
        out.push_str(&format!(
            "\n  {selected} {}  {}  [{}]{}",
            o["index"],
            o["label"].as_str().unwrap_or("?"),
            o["name"].as_str().unwrap_or("?"),
            if o["running"].as_bool().unwrap_or(false) { " running" } else { "" }
        ));
    }
    let apps = status["apps"].as_array().cloned().unwrap_or_default();
    if apps.is_empty() {
        out.push_str("\n\nApps: none");
    } else {
        out.push_str("\n\nApps:");
        for a in apps {
            let vol = (a["volume"].as_f64().unwrap_or(1.0) * 100.0).round() as i32;
            let muted = if a["mute"].as_bool().unwrap_or(false) { " muted" } else { "" };
            let detail = a["detail"].as_str().filter(|d| !d.is_empty()).map(|d| format!(" — {d}")).unwrap_or_default();
            out.push_str(&format!(
                "\n  #{}  {}  {}%  [{}]{} {}{}",
                a["id"],
                a["name"].as_str().unwrap_or("?"),
                vol,
                a["sink"].as_str().unwrap_or("?"),
                if a["routed"].as_bool().unwrap_or(false) { " routed" } else { "" },
                detail,
                muted
            ));
        }
    }
    out
}

fn find_entry(entries: &[Entry], query: &str) -> Result<Entry, String> {
    let q = query.trim();
    if q.is_empty() {
        return Err("preset name is required".into());
    }
    if let Some(e) = entries.iter().find(|e| e.preset.name.eq_ignore_ascii_case(q)) {
        return Ok(e.clone());
    }
    let needle = q.to_lowercase();
    let hits: Vec<&Entry> = entries.iter().filter(|e| e.preset.name.to_lowercase().contains(&needle)).collect();
    match hits.len() {
        1 => Ok(hits[0].clone()),
        0 => Err(format!("no preset matching \"{q}\"")),
        _ => Err(format!(
            "ambiguous preset \"{q}\": {}",
            hits.iter().take(6).map(|e| e.preset.name.as_str()).collect::<Vec<_>>().join(", ")
        )),
    }
}

fn write_new_preset(mut preset: Preset) -> Result<(String, PathBuf), String> {
    let name = preset.name.trim().to_string();
    if name.is_empty() {
        return Err("preset name cannot be empty".into());
    }
    preset.name = name.clone();
    let preset = presets::normalize(preset);
    if let Some(other) = library()?
        .into_iter()
        .find(|e| e.group != Group::Saved && e.preset.name.eq_ignore_ascii_case(&preset.name))
    {
        return Err(format!(
            "a {} preset is already named \"{}\"; choose another name",
            other.group.title(),
            other.preset.name
        ));
    }
    let path = presets::save_preset(&preset)?;
    Ok((preset.name, path))
}

fn notify_app(select: Option<&str>) -> Result<Option<Value>, String> {
    // Ping first so a stopped app is silently skipped rather than reported as an error.
    if rpc(json!({"cmd": "ping"})).is_err() {
        return Ok(None);
    }
    let mut status = rpc(json!({"cmd": "rescan", "notify": true}))?;
    if let Some(name) = select {
        status = rpc(json!({"cmd": "select", "name": name}))?;
    }
    Ok(Some(status))
}

fn parse_bool_arg(arg: Option<&String>) -> Result<Option<bool>, String> {
    match arg.map(|s| s.trim().to_ascii_lowercase()) {
        None => Ok(None),
        Some(v) if matches!(v.as_str(), "on" | "true" | "1" | "yes") => Ok(Some(true)),
        Some(v) if matches!(v.as_str(), "off" | "false" | "0" | "no") => Ok(Some(false)),
        Some(v) => Err(format!("expected on or off, got \"{v}\"")),
    }
}

fn parse_band_spec(spec: &str) -> Result<Band, String> {
    let parts: Vec<&str> = spec.split(',').map(str::trim).collect();
    if parts.len() < 2 || parts.len() > 4 {
        return Err(format!("band \"{spec}\": use freq,gain[,q[,kind]]"));
    }
    let num = |i: usize, what: &str| -> Result<f32, String> {
        let v: f32 = parts[i]
            .parse()
            .map_err(|_| format!("band \"{spec}\": {what} is not a number"))?;
        if !v.is_finite() {
            return Err(format!("band \"{spec}\": {what} must be finite"));
        }
        Ok(v)
    };
    let freq = num(0, "frequency")?;
    let gain = num(1, "gain")?;
    let q = if parts.len() >= 3 && !parts[2].is_empty() { num(2, "Q")? } else { DEFAULT_Q };
    let kind = if parts.len() >= 4 && !parts[3].is_empty() {
        BandKind::from_label(parts[3]).ok_or_else(|| format!("band \"{spec}\": unknown filter type \"{}\"", parts[3]))?
    } else {
        BandKind::Peaking
    };
    Ok(Band { freq, gain, q, kind })
}

fn create_from_args(name: &str, rest: &[String]) -> Result<(Value, String), String> {
    let mut preamp = 0.0f32;
    let mut bands: Vec<Band> = Vec::new();
    let mut i = 0;
    while i < rest.len() {
        match rest[i].as_str() {
            "--preamp" => {
                let value = rest.get(i + 1).ok_or("--preamp needs a value")?;
                preamp = value.parse::<f32>().map_err(|_| format!("invalid preamp \"{value}\""))?;
                if !preamp.is_finite() {
                    return Err("preamp must be finite".into());
                }
                i += 2;
            }
            "--band" => {
                let value = rest.get(i + 1).ok_or("--band needs a value like 100,3,0.7,lo-shelf")?;
                bands.push(parse_band_spec(value)?);
                i += 2;
            }
            other => return Err(format!("unknown create option \"{other}\"")),
        }
    }
    if bands.len() > presets::BANDS {
        return Err(format!("Refect shows at most {} bands; got {}", presets::BANDS, bands.len()));
    }
    let mut preset = presets::flat(name);
    preset.preamp = preamp;
    for (slot, band) in preset.bands.iter_mut().zip(bands.into_iter()) {
        *slot = band;
    }
    let (saved_name, path) = write_new_preset(preset)?;
    let status = notify_app(None)?;
    let data = json!({
        "name": saved_name,
        "path": path.display().to_string(),
        "app_notified": status.is_some(),
    });
    let human = format!("Created \"{saved_name}\" at {}", path.display());
    Ok((data, human))
}

fn import_from_args(file: &str, name: Option<&str>, select: bool) -> Result<(Value, String), String> {
    let path = PathBuf::from(file);
    let bytes = std::fs::read(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
    if bytes.len() > 4 * 1024 * 1024 {
        return Err("preset file is too large (limit 4 MB)".into());
    }
    let text = String::from_utf8(bytes).map_err(|_| "preset file is not UTF-8 text".to_string())?;
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("Imported");
    let mut preset = parse_any(&text, stem)?;
    if let Some(n) = name.map(str::trim).filter(|n| !n.is_empty()) {
        preset.name = n.to_string();
    }
    let (saved_name, saved_path) = write_new_preset(preset)?;
    let status = notify_app(if select { Some(&saved_name) } else { None })?;
    let data = json!({
        "name": saved_name,
        "path": saved_path.display().to_string(),
        "selected": select && status.is_some(),
        "app_notified": status.is_some(),
    });
    let mut human = format!("Imported \"{saved_name}\" to {}", saved_path.display());
    if select && status.is_some() {
        human.push_str(&format!("\nSelected \"{saved_name}\"."));
    }
    Ok((data, human))
}

/// Starts Refect, or asks the one that runs to show its window; `open` finishes by itself.
#[cfg(target_os = "macos")]
fn start_refect() -> Result<Child, String> {
    let mut command = Command::new("open");
    match std::env::var_os("REFECT_BIN") {
        Some(app) => command.arg(app),
        None => command.args(["-b", "io.github.wixisse.refect"]),
    };
    let null = std::process::Stdio::null;
    command.stdin(null()).stdout(null()).stderr(std::process::Stdio::piped()).spawn().map_err(|e| format!("open: {e}"))
}

/// Why the started process failed; `open` says it itself.
#[cfg(target_os = "macos")]
fn failure(child: &mut Child, _: ExitStatus) -> String {
    match std::io::read_to_string(child.stderr.take().unwrap()) {
        Ok(cause) => format!("open: {}", cause.trim()),
        Err(e) => format!("open: {e}"),
    }
}

#[cfg(not(target_os = "macos"))]
fn failure(_: &mut Child, status: ExitStatus) -> String {
    format!("Refect exited early ({status}).")
}

/// The names of the app: a release ships `Refect`, `install.sh` links it as `refect`.
#[cfg(target_os = "linux")]
const APP_NAMES: [&str; 2] = ["Refect", "refect"];
#[cfg(windows)]
const APP_NAMES: [&str; 1] = ["Refect.exe"];

/// Starts Refect, or asks the one that runs to show its window.
#[cfg(not(target_os = "macos"))]
fn start_refect() -> Result<Child, String> {
    let find = |dir: PathBuf| APP_NAMES.iter().map(|name| dir.join(name)).find(|p| p.is_file());
    let bin = match std::env::var_os("REFECT_BIN") {
        Some(custom) => PathBuf::from(custom),
        None => std::env::current_exe()
            .ok()
            .and_then(|exe| find(exe.parent()?.to_path_buf()))
            .or_else(|| std::env::split_paths(&std::env::var_os("PATH")?).find_map(find))
            .ok_or("cannot find the Refect executable (set REFECT_BIN or run nsh run)")?,
    };
    let mut command = Command::new(&bin);
    #[cfg(target_os = "linux")]
    unsafe {
        use std::os::unix::process::CommandExt;
        command.pre_exec(|| if libc::setsid() < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
    }
    let null = std::process::Stdio::null;
    command.stdin(null()).stdout(null()).stderr(null()).spawn().map_err(|e| format!("launch {}: {e}", bin.display()))
}

const OPEN_TIMEOUT: Duration = Duration::from_secs(8);
const OPEN_CHECK: Duration = Duration::from_millis(80);

/// Lets a failure pass that may be gone when asked again; any other ends `open`.
fn passing(e: std::io::Error) -> Result<(), String> {
    match e.kind() {
        ErrorKind::TimedOut | ErrorKind::InvalidData => Ok(()),
        // One that quits cuts its clients off.
        ErrorKind::UnexpectedEof | ErrorKind::BrokenPipe | ErrorKind::ConnectionReset => Ok(()),
        _ => Err(format!("Could not query Refect's control channel: {e}.")),
    }
}

/// Waits before asking again; false once `deadline` has passed.
fn again(deadline: Instant) -> bool {
    std::thread::sleep(OPEN_CHECK.min(deadline.saturating_duration_since(Instant::now())));
    Instant::now() < deadline
}

/// Whether a Refect holds the lock, also one that does not answer.
fn locked() -> Result<bool, String> {
    Instance::held(&refect_core::paths::run_dir()?).map_err(|e| e.to_string())
}

/// The Refect that runs before another is started, once it is certain whether one does.
fn already_running(deadline: Instant) -> Result<Option<u64>, String> {
    loop {
        match running_process(deadline) {
            Ok(Some(process)) => return Ok(Some(process)),
            // One that starts, quits or lost its channel holds the lock and does not answer.
            Ok(None) if !locked()? => return Ok(None),
            Ok(None) => {}
            Err(e) => passing(e)?,
        }
        if !again(deadline) {
            return Err("Could not confirm whether Refect is running within 8 seconds; did not start a new instance or open the window.".into());
        }
    }
}

fn launch_refect() -> Result<(Value, String), String> {
    let deadline = Instant::now() + OPEN_TIMEOUT;
    let before = already_running(deadline)?;
    let mut child = start_refect()?;
    let gone = || Err("Refect exited while opening and is no longer running.".into());
    loop {
        let now = running_process(deadline);
        // Read after the answer, which may have taken long enough for the child to exit.
        let exited = child.try_wait().map_err(|e| format!("wait for Refect: {e}"))?;
        if let Some(status) = exited.filter(|status| !status.success()) {
            return Err(failure(&mut child, status));
        }
        match now {
            Ok(Some(process)) => {
                let own = process == u64::from(child.id());
                // On macOS the child is `open`, which does not name the process it started.
                let new = if cfg!(target_os = "macos") { exited.is_some() && Some(process) != before } else { own && exited.is_none() };
                if new {
                    return Ok((json!({"running": true, "launched": true}), "Launched Refect.".into()));
                }
                // It was Refect itself, and has quit since it answered.
                if own {
                    return gone();
                }
                // The child exits well once the Refect that runs has its request.
                if exited.is_some() {
                    return Ok((json!({"running": true, "launched": false}), "Asked running Refect to open its window.".into()));
                }
            }
            // `open` ends before the app it starts takes the lock.
            Ok(None) if !cfg!(target_os = "macos") && exited.is_some() && !locked()? => return gone(),
            Ok(None) => {}
            Err(e) => passing(e)?,
        }
        if !again(deadline) {
            return Err("Could not confirm that Refect is ready within 8 seconds.".into());
        }
    }
}

/// The preset library; files that could not be read are named on stderr.
fn library() -> Result<Vec<Entry>, String> {
    let library = presets::load_library()?;
    for error in &library.errors {
        eprintln!("{error}");
    }
    Ok(library.entries)
}

fn installed_set() -> Result<std::collections::BTreeSet<String>, String> {
    Ok(Settings::load(&refect_core::paths::config_dir()?.join("settings.json"))?.installed)
}

fn main() {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let json_mode = raw.iter().any(|a| a == "--json");
    let args: Vec<String> = raw.into_iter().filter(|a| a != "--json").collect();
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help" | "help") {
        out(HELP);
        std::process::exit(0);
    }
    if matches!(args[0].as_str(), "-V" | "--version") {
        out(&format!("refect-cli {}", env!("CARGO_PKG_VERSION")));
        std::process::exit(0);
    }
    let command = args[0].as_str();
    let rest = &args[1..];
    let result: Result<(Value, String), String> = (|| {
    match command {
        "status" => rpc(json!({"cmd": "status"})).map(|s| (s.clone(), status_detail(&s))),
        "appearance" | "theme" => rpc(json!({"cmd": "appearance"})).map(|a| (a.clone(), appearance_summary(&a))),
        "presets" | "list" => {
            let data = match rpc(json!({"cmd": "status"})) {
                Ok(status) => json!({"presets": status["library"]}),
                Err(_) => {
                    let installed = installed_set()?;
                    let list: Vec<Value> = library()?
                        .into_iter()
                        .enumerate()
                        .filter(|(_, e)| e.group == Group::Saved || installed.contains(&e.preset.name))
                        .map(|(i, e)| {
                            json!({
                                "index": i,
                                "name": e.preset.name,
                                "group": e.group.title(),
                                "group_key": e.group.key(),
                                "active": false,
                                "modified": false,
                            })
                        })
                        .collect();
                    json!({"presets": list})
                }
            };
            let mut lines = Vec::new();
            let mut last_group = "";
            for e in data["presets"].as_array().into_iter().flatten() {
                let group = e["group"].as_str().unwrap_or("");
                if group != last_group {
                    if !lines.is_empty() { lines.push(String::new()); }
                    lines.push(group.to_string());
                    last_group = group;
                }
                let mark = if e["active"].as_bool().unwrap_or(false) { "*" } else { " " };
                lines.push(format!("{mark} {}", e["name"].as_str().unwrap_or("?")));
            }
            Ok((data, lines.join("\n")))
        }
        "catalog" | "library" => rpc(json!({"cmd": "catalog"})).map(|data| {
            let mut lines = Vec::new();
            for e in data["presets"].as_array().into_iter().flatten() {
                let mark = if e["installed"].as_bool().unwrap_or(false) { "*" } else { " " };
                let edited = if e["modified"].as_bool().unwrap_or(false) { " (edited)" } else { "" };
                lines.push(format!("{mark} {}{edited}", e["name"].as_str().unwrap_or("?")));
            }
            (data, lines.join("\n"))
        }),
        "install" | "remove" | "uninstall" => {
            let name = rest.join(" ");
            if name.trim().is_empty() {
                return Err(format!("usage: refect-cli {command} <name>"));
            }
            let cmd_name = if command == "install" { "install" } else { "uninstall" };
            rpc(json!({"cmd": cmd_name, "name": name})).map(|s| {
                let verb = if command == "install" { "Installed" } else { "Removed" };
                let target = s["preset"]["name"].as_str().unwrap_or(name.trim());
                let line = if command == "install" {
                    format!("{verb} {target}.")
                } else {
                    format!("{verb} {}.", name.trim())
                };
                (s.clone(), format!("{line}\n{}", status_summary(&s)))
            })
        }
        "preset" | "select" => {
            let name = rest.first().ok_or("usage: refect-cli preset <name>")?;
            rpc(json!({"cmd": "select", "name": name})).map(|s| (s.clone(), status_summary(&s)))
        }
        "rescan" => rpc(json!({"cmd": "rescan"})).map(|s| (s.clone(), format!("Rescanned preset folders.\n{}", status_summary(&s)))),
        "bypass" => {
            let on = parse_bool_arg(rest.first())?;
            let mut cmd = json!({"cmd": "bypass"});
            if let Some(on) = on {
                cmd["on"] = json!(on);
            }
            rpc(cmd).map(|s| (s.clone(), status_summary(&s)))
        }
        "reset" | "revert" => {
            let mut cmd = json!({"cmd": "reset"});
            if !rest.is_empty() {
                cmd["name"] = json!(rest.join(" "));
            }
            rpc(cmd).map(|s| (s.clone(), format!("Reset to preset defaults.\n{}", status_summary(&s))))
        }
        "auto-preamp" => {
            let on = parse_bool_arg(rest.first())?;
            let mut cmd = json!({"cmd": "auto-preamp"});
            if let Some(on) = on {
                cmd["on"] = json!(on);
            }
            rpc(cmd).map(|s| (s.clone(), status_summary(&s)))
        }
        "autoload" => {
            let mut cmd = json!({"cmd": "autoload"});
            match rest.first().map(|s| s.as_str()) {
                None => {
                    let s = rpc(json!({"cmd": "status"}))?;
                    let links = s["autoload"].clone();
                    let human = match links.as_object() {
                        Some(m) if !m.is_empty() => m
                            .iter()
                            .map(|(out, preset)| {
                                let label = s["outputs"]
                                    .as_array()
                                    .and_then(|list| list.iter().find(|o| o["name"].as_str() == Some(out.as_str())))
                                    .and_then(|o| o["label"].as_str())
                                    .unwrap_or(out);
                                format!("{} → {}", label, preset.as_str().unwrap_or("?"))
                            })
                            .collect::<Vec<_>>()
                            .join("\n"),
                        _ => "No autoloaded presets.".to_string(),
                    };
                    return Ok((json!({"autoload": links, "output": s["output"]}), human));
                }
                Some("clear") => cmd["clear"] = json!(true),
                Some("off" | "none" | "unlink") => cmd["off"] = json!(true),
                Some(_) => cmd["preset"] = json!(rest.join(" ")),
            }
            rpc(cmd).map(|s| (s.clone(), status_summary(&s)))
        }
        "preamp" => {
            let value = rest.first().ok_or("usage: refect-cli preamp <db>")?;
            let db: f32 = value.parse().map_err(|_| format!("invalid preamp \"{value}\""))?;
            if !db.is_finite() {
                emit(json_mode, Err("preamp must be finite".into()));
            }
            rpc(json!({"cmd": "preamp", "db": db})).map(|s| (s.clone(), status_summary(&s)))
        }
        "band" => {
            let index: u64 = rest
                .first()
                .ok_or("usage: refect-cli band <1-10> [--freq Hz] [--gain dB] [--q Q] [--type kind]")?
                .parse()
                .map_err(|_| "band index must be a number from 1 to 10".to_string())?;
            let mut cmd = json!({"cmd": "band", "index": index});
            let mut i = 1;
            while i < rest.len() {
                let key = match rest[i].as_str() {
                    "--freq" | "--frequency" => "freq",
                    "--gain" => "gain",
                    "--q" => "q",
                    "--type" | "--kind" => "kind",
                    other => emit(json_mode, Err(format!("unknown band option \"{other}\""))),
                };
                let value = rest.get(i + 1).ok_or_else(|| format!("{} needs a value", rest[i]))?;
                if key == "kind" {
                    if BandKind::from_label(value).is_none() {
                        emit(json_mode, Err(format!("unknown filter type \"{value}\"")));
                    }
                    cmd[key] = json!(value);
                } else {
                    let n: f32 = value.parse().map_err(|_| format!("invalid number \"{value}\""))?;
                    if !n.is_finite() {
                        emit(json_mode, Err("band values must be finite".into()));
                    }
                    cmd[key] = json!(n);
                }
                i += 2;
            }
            if cmd.as_object().map(|o| o.len() <= 2).unwrap_or(true) {
                emit(json_mode, Err("give at least one of --freq, --gain, --q or --type".into()));
            }
            rpc(cmd).map(|s| {
                let band = s["preset"]["bands"]
                    .as_array()
                    .and_then(|bands| bands.iter().find(|b| b["index"].as_u64() == Some(index)))
                    .cloned()
                    .unwrap_or(Value::Null);
                let line = if band.is_null() {
                    status_summary(&s)
                } else {
                    format!(
                        "Band {} · {} · {} · {} · Q {:.2}{}\n{}",
                        band["index"],
                        band["kind"].as_str().unwrap_or("?"),
                        fmt_freq(band["freq"].as_f64().unwrap_or(0.0)),
                        fmt_db(band["gain"].as_f64().unwrap_or(0.0)),
                        band["q"].as_f64().unwrap_or(0.0),
                        if band["on"].as_bool().unwrap_or(false) { "" } else { " · off" },
                        status_summary(&s)
                    )
                };
                (s, line)
            })
        }
        "outputs" => rpc(json!({"cmd": "status"})).map(|s| {
            let mut lines = Vec::new();
            for o in s["outputs"].as_array().into_iter().flatten() {
                let mark = if o["selected"].as_bool().unwrap_or(false) { "*" } else { " " };
                lines.push(format!(
                    "{mark} {}  {}  [{}]{}",
                    o["index"],
                    o["label"].as_str().unwrap_or("?"),
                    o["name"].as_str().unwrap_or("?"),
                    if o["running"].as_bool().unwrap_or(false) { " running" } else { "" }
                ));
            }
            let data = json!({"outputs": s["outputs"], "selected": s["output"], "selected_label": s["output_label"]});
            (data, lines.join("\n"))
        }),
        "output" => {
            let first = rest.first().map(|s| s.as_str()).unwrap_or("");
            if first.eq_ignore_ascii_case("next") {
                return rpc(json!({"cmd": "output", "next": true})).map(|s| (s.clone(), status_summary(&s)));
            }
            if first.eq_ignore_ascii_case("auto") {
                let on = parse_bool_arg(rest.get(1))?;
                let mut cmd = json!({"cmd": "auto-output"});
                if let Some(on) = on {
                    cmd["on"] = json!(on);
                }
                return rpc(cmd).map(|s| (s.clone(), status_summary(&s)));
            }
            let query = rest.join(" ");
            if query.trim().is_empty() {
                emit(json_mode, Err("usage: refect-cli output <name|label|index|next|auto [on|off]>".into()));
            }
            rpc(json!({"cmd": "output", "name": query.trim()})).map(|s| (s.clone(), status_summary(&s)))
        }
        "apps" => rpc(json!({"cmd": "status"})).map(|s| {
            let apps = s["apps"].as_array().cloned().unwrap_or_default();
            if apps.is_empty() {
                return (json!({"apps": apps}), "No application audio streams.".into());
            }
            let lines: Vec<String> = apps
                .iter()
                .map(|a| {
                    format!(
                        "#{}  {}  {}%  [{}]{}{}",
                        a["id"],
                        a["name"].as_str().unwrap_or("?"),
                        (a["volume"].as_f64().unwrap_or(1.0) * 100.0).round() as i32,
                        a["sink"].as_str().unwrap_or("?"),
                        if a["mute"].as_bool().unwrap_or(false) { "  muted" } else { "" },
                        a["detail"].as_str().filter(|d| !d.is_empty()).map(|d| format!("  — {d}")).unwrap_or_default()
                    )
                })
                .collect();
            (json!({"apps": apps}), lines.join("\n"))
        }),
        "app-mute" => {
            let id: u32 = rest
                .first()
                .ok_or("usage: refect-cli app-mute <id> [on|off]")?
                .parse()
                .map_err(|_| "app id must be a number".to_string())?;
            let mute = parse_bool_arg(rest.get(1))?;
            let mut cmd = json!({"cmd": "app-mute", "id": id});
            if let Some(mute) = mute {
                cmd["mute"] = json!(mute);
            }
            rpc(cmd).map(|s| (s.clone(), status_detail(&s)))
        }
        "app-volume" => {
            let id: u32 = rest
                .first()
                .ok_or("usage: refect-cli app-volume <id> <percent>")?
                .parse()
                .map_err(|_| "app id must be a number".to_string())?;
            let pct_text = rest.get(1).ok_or("usage: refect-cli app-volume <id> <percent>")?;
            let pct: f32 = pct_text
                .trim_end_matches('%')
                .parse()
                .map_err(|_| format!("invalid volume \"{pct_text}\""))?;
            if !pct.is_finite() {
                emit(json_mode, Err("volume must be finite".into()));
            }
            let volume = (pct.clamp(0.0, 100.0) / 100.0) as f64;
            rpc(json!({"cmd": "app-volume", "id": id, "volume": volume}))
                .map(|s| (s.clone(), status_detail(&s)))
        }
        "save" => {
            let mut cmd = json!({"cmd": "save"});
            if let Some(name) = rest.first().map(|s| s.trim()).filter(|s| !s.is_empty()) {
                cmd["name"] = json!(name);
            }
            rpc(cmd).map(|s| (s.clone(), format!("Saved.\n{}", status_summary(&s))))
        }
        "create" => {
            let name = rest.first().ok_or("usage: refect-cli create <name> [--preamp dB] [--band freq,gain[,q[,kind]]]...")?;
            create_from_args(name, &rest[1..])
        }
        "import" => {
            let file = rest.first().ok_or("usage: refect-cli import <file> [name] [--select]")?;
            let mut select = false;
            let mut name: Option<&str> = None;
            let mut i = 1;
            while i < rest.len() {
                if rest[i] == "--select" {
                    select = true;
                } else if name.is_none() {
                    name = Some(rest[i].as_str());
                } else {
                    emit(json_mode, Err(format!("unexpected argument \"{}\"", rest[i])));
                }
                i += 1;
            }
            import_from_args(file, name, select)
        }
        "delete" | "rm" => {
            let name = rest.first().ok_or("usage: refect-cli delete <name>")?;
            match presets::delete_saved(name) {
                Ok(path) => {
                    let status = notify_app(None)?;
                    let data = json!({"name": name, "path": path.display().to_string(), "app_notified": status.is_some()});
                    let mut human = format!("Deleted saved preset \"{name}\" ({}).", path.display());
                    if let Some(status) = status {
                        human.push_str(&format!("\n{}", status_summary(&status)));
                    }
                    Ok((data, human))
                }
                Err(e) => Err(e),
            }
        }
        "show" => {
            let name = rest.first().ok_or("usage: refect-cli show <name>")?;
            let entries = library()?;
            let entry = find_entry(&entries, name)?;
            let value = serde_json::to_value(&entry.preset).map_err(|e| e.to_string())?;
            let human = serde_json::to_string_pretty(&entry.preset).map_err(|e| e.to_string())?;
            Ok((value, human))
        }
        "export" => {
            let name = rest.first().ok_or("usage: refect-cli export <name> <file> [--raw]")?;
            let file = rest.get(1).ok_or("usage: refect-cli export <name> <file> [--raw]")?;
            let raw = rest.iter().any(|a| a == "--raw");
            let entries = library()?;
            let entry = find_entry(&entries, name)?;
            let text = if raw {
                serde_json::to_string_pretty(&entry.preset).map_err(|e| e.to_string())? + "\n"
            } else {
                to_easyeffects(&entry.preset)
            };
            if file == "-" {
                Ok((json!({"format": if raw { "refect" } else { "easyeffects" }, "stdout": true}), text))
            } else {
                let path = Path::new(file);
                std::fs::write(path, &text).map_err(|e| format!("write {}: {e}", path.display()))?;
                Ok((
                    json!({"format": if raw { "refect" } else { "easyeffects" }, "path": path.display().to_string()}),
                    format!("Exported \"{}\" to {}.", entry.preset.name, path.display()),
                ))
            }
        }
        "open" | "launch" => launch_refect(),
        other => Err(format!("unknown command \"{other}\". Run `refect-cli --help`.")),
    }
    })();
    emit(json_mode, result);
}
