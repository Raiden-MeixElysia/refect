use refect_core::presets::Group;
use refect_core::settings::{Accent, PresetFilter, PresetSort, Settings, ThemeMode};
use refect_core::state::State;
use refect_dsp::BandKind;
use std::path::PathBuf;

const HD600: &str = "Sennheiser HD 600";
const K371: &str = "AKG K371";

fn folder(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).unwrap();
    }
    dir
}

fn index(s: &State, name: &str) -> usize {
    s.entries().iter().position(|e| e.preset.name == name).unwrap()
}

fn open(s: &mut State, name: &str) {
    let i = index(s, name);
    s.select(i);
}

#[test]
fn drafts_stay_with_their_preset_and_revert_one_at_a_time() {
    let mut s = State::open(folder("state-drafts"));
    open(&mut s, HD600);
    let original = s.preset().clone();
    s.edit_band(0, |b| b.gain = 1.0);
    open(&mut s, K371);
    let (hd, akg) = (index(&s, HD600), index(&s, K371));
    assert!(s.is_modified(hd) && !s.is_modified(akg));
    s.select(hd);
    assert_eq!(s.preset().bands[0].gain, 1.0);
    s.revert(hd);
    assert_eq!(*s.preset(), original);
    assert!(!s.is_modified(hd));
}

#[test]
fn a_cancelled_new_preset_returns_to_the_edited_one() {
    let mut s = State::open(folder("state-cancel"));
    open(&mut s, HD600);
    s.edit_band(0, |b| b.gain = 1.0);
    let before = s.preset().clone();
    s.start_new();
    assert!(s.is_creating() && s.current().is_none());
    assert!(s.preset().bands.iter().all(|b| b.gain == 0.0));
    s.start_copy();
    assert_eq!(s.preset().bands, before.bands);
    s.cancel_new();
    assert_eq!(*s.preset(), before);
    assert_eq!(s.current(), Some(index(&s, HD600)));
}

#[test]
fn saving_a_new_preset_opens_it_and_keeps_the_previous_edits() {
    let mut s = State::open(folder("state-save"));
    open(&mut s, HD600);
    s.edit_band(0, |b| b.gain = 1.0);
    s.start_new();
    s.edit_band(0, |b| b.gain = 4.0);
    assert_eq!(s.save_as("  ").unwrap_err(), "Give your preset a name first.");
    assert!(s.save_as("sennheiser hd 600").unwrap_err().contains("AutoEQ"));
    s.save_as("Desk").unwrap();
    assert!(!s.is_creating());
    assert_eq!(s.current(), Some(index(&s, "Desk")));
    assert_eq!(s.preset().bands[0].gain, 4.0);
    assert!(s.is_modified(index(&s, HD600)));
}

#[test]
fn changes_save_to_disk_and_deleting_another_preset_keeps_the_open_one() {
    let dir = folder("state-delete");
    let mut s = State::open(dir.clone());
    for name in ["Alpha", "Beta"] {
        s.start_new();
        s.save_as(name).unwrap();
    }
    s.edit_band(0, |b| b.gain = 2.0);
    s.save_changes().unwrap();
    s.edit_band(1, |b| b.gain = 3.0);
    s.set_autoload("speaker", Some("Alpha")).unwrap();
    s.delete(index(&s, "Alpha")).unwrap();
    assert_eq!(s.current(), Some(index(&s, "Beta")));
    assert_eq!(s.preset().bands[1].gain, 3.0);
    assert!(s.settings().autoload.is_empty());
    let reopened = State::open(dir);
    let beta = &reopened.entries()[index(&reopened, "Beta")].preset;
    assert_eq!((beta.bands[0].gain, beta.bands[1].gain), (2.0, 0.0));
    s.delete(index(&s, "Beta")).unwrap();
    assert_eq!((s.current(), s.preset().name.as_str()), (None, "Flat"));
}

#[test]
fn the_preamp_guard_follows_edits_until_the_preamp_is_set_by_hand() {
    let mut s = State::open(folder("state-preamp"));
    s.set_auto_preamp(true).unwrap();
    open(&mut s, HD600);
    assert!((-8.0..-5.0).contains(&s.preset().preamp), "{}", s.preset().preamp);
    assert!(!s.is_modified(index(&s, HD600)));
    let trimmed = s.preset().preamp;
    s.edit_band(0, |b| b.gain = 12.0);
    assert!(s.preset().preamp < trimmed);
    s.set_preamp(1.0).unwrap();
    assert!(!s.settings().auto_preamp);
    assert_eq!(s.preset().preamp, 1.0);
}

#[test]
fn a_band_turned_back_on_keeps_its_type_and_wild_values_are_clamped() {
    let mut s = State::open(folder("state-band"));
    s.edit_band(5, |b| b.kind = BandKind::HighShelf);
    s.set_band_on(5, false);
    assert_eq!(s.preset().bands[5].kind, BandKind::Off);
    s.set_band_on(5, true);
    assert_eq!(s.preset().bands[5].kind, BandKind::HighShelf);
    s.edit_band(0, |b| (b.freq, b.gain, b.q) = (f32::NAN, 90.0, 0.0));
    let band = s.preset().bands[0];
    assert_eq!((band.freq, band.gain, band.q), (1000.0, 24.0, 0.1));
}

#[test]
fn an_output_opens_its_linked_preset_and_reports_a_missing_one() {
    let mut s = State::open(folder("state-autoload"));
    s.set_installed(HD600, true).unwrap();
    s.set_autoload("speaker", Some(HD600)).unwrap();
    s.set_autoload("hdmi", Some("Flat")).unwrap();
    s.set_autoload("usb", Some("Gone")).unwrap();
    s.set_output("speaker").unwrap();
    assert_eq!(s.preset().name, HD600);
    s.set_output("hdmi").unwrap();
    assert_eq!(s.preset().name, "Flat");
    assert_eq!(s.set_output("usb").unwrap_err(), "Could not find preset Gone for usb.");
    s.set_installed(HD600, false).unwrap();
    assert!(!s.settings().autoload.contains_key("speaker"));
}

#[test]
fn the_list_shows_installed_presets_in_the_chosen_order() {
    let mut s = State::open(folder("state-list"));
    assert!(s.listed(Group::AutoEq, "").is_empty());
    s.set_installed(HD600, true).unwrap();
    s.set_installed(K371, true).unwrap();
    let (hd, akg) = (index(&s, HD600), index(&s, K371));
    assert_eq!(s.listed(Group::AutoEq, ""), [hd, akg]);
    s.change_settings(|p| p.preset_sort = PresetSort::Name).unwrap();
    assert_eq!(s.listed(Group::AutoEq, ""), [akg, hd]);
    assert_eq!(s.listed(Group::AutoEq, " senn "), [hd]);
    s.select(akg);
    s.change_settings(|p| p.preset_filter = PresetFilter::InUse).unwrap();
    assert_eq!(s.listed(Group::AutoEq, ""), [akg]);
    assert_eq!(s.filter_count(PresetFilter::All), 2);
}

#[test]
fn only_the_preset_a_link_opens_counts_as_in_use() {
    let dir = folder("state-in-use");
    let mut s = State::open(dir.clone());
    s.set_installed(K371, true).unwrap();
    s.start_new();
    s.save_as("Twin").unwrap();
    let file = dir.join("presets").join(s.entries()[index(&s, "Twin")].file().unwrap());
    std::fs::copy(&file, file.with_file_name("twin-copy.json")).unwrap();
    s.rescan().unwrap();
    assert_eq!(s.entries().iter().filter(|e| e.preset.name == "Twin").count(), 2);
    s.set_autoload("speaker", Some("Twin")).unwrap();
    open(&mut s, K371);
    assert_eq!((s.filter_count(PresetFilter::All), s.filter_count(PresetFilter::InUse)), (3, 2));
}

#[test]
fn settings_written_by_the_previous_app_load_and_survive_a_restart() {
    let dir = folder("state-settings");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("settings.json"), r#"{"accent":"teal","auto_output":false,"auto_preamp":true,"autoload":{"speaker":"AKG K371"},"corner":"round","fill_curve":false,"font":"mono","installed_presets":["AKG K371"],"preset_compact":false,"preset_filter":"autoeq","preset_sort":"preamp","show_grid":false,"show_preamp":false,"show_spectrum":false,"sidebar_animation":false,"sidebar_pinned":false,"text_size":"large","theme":"omarchy","theme_pack":"nord","user_scale":1.25,"viz":"mirror"}"#).unwrap();
    let mut s = State::open(dir.clone());
    assert_eq!(s.errors().count(), 0);
    assert_eq!((s.settings().theme, s.settings().accent, s.settings().user_scale), (ThemeMode::Omarchy, Accent::Teal, 1.25));
    s.change_settings(Settings::reset_look).unwrap();
    let reopened = State::open(dir);
    assert_eq!(reopened.settings(), s.settings());
    assert_eq!(reopened.settings().theme, ThemeMode::System);
    assert_eq!(reopened.settings().preset_filter, PresetFilter::AutoEq);
    assert!(reopened.settings().installed.contains(K371));
}

#[test]
fn a_broken_settings_file_is_reported_and_never_overwritten() {
    let dir = folder("state-broken");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("settings.json");
    std::fs::write(&path, r#"{"theme":"purple"}"#).unwrap();
    let mut s = State::open(dir);
    assert!(s.errors().next().unwrap().starts_with("Invalid settings in "));
    for _ in 0..2 {
        assert!(s.set_installed(HD600, true).is_err(), "a retry must fail as well");
    }
    assert!(s.settings().installed.is_empty());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), r#"{"theme":"purple"}"#);
    s.save_as("Desk").unwrap();
    s.delete(index(&s, "Desk")).unwrap();
}

#[test]
fn settings_that_are_not_an_object_are_rejected() {
    let dir = folder("state-array");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("settings.json"), "[]").unwrap();
    assert!(State::open(dir).errors().next().unwrap().starts_with("Invalid settings in "));
}

#[test]
fn a_saved_file_broken_while_open_is_rewritten_in_place_or_deleted() {
    let dir = folder("state-corrupt");
    let mut s = State::open(dir.clone());
    s.save_as("Desk").unwrap();
    let file = dir.join("presets").join("desk.json");
    std::fs::write(&file, "{ broken").unwrap();
    s.edit_band(0, |b| b.gain = 2.0);
    s.save_changes().unwrap();
    assert_eq!(std::fs::read_dir(dir.join("presets")).unwrap().count(), 1);
    assert_eq!(s.preset().bands[0].gain, 2.0);
    std::fs::write(&file, "{ broken").unwrap();
    s.delete(index(&s, "Desk")).unwrap();
    assert!(!file.exists());
}

#[test]
fn reverting_during_a_new_preset_holds_after_cancel() {
    let mut s = State::open(folder("state-revert-origin"));
    open(&mut s, HD600);
    let original = s.preset().clone();
    s.edit_band(0, |b| b.gain = 1.0);
    s.start_new();
    s.revert(index(&s, HD600));
    s.cancel_new();
    assert_eq!(*s.preset(), original);
}

#[test]
fn blank_autoload_links_are_not_stored() {
    let mut s = State::open(folder("state-blank-link"));
    s.set_autoload("", Some(HD600)).unwrap();
    assert!(s.settings().autoload.is_empty());
    s.set_autoload("speaker", Some(HD600)).unwrap();
    s.set_autoload("speaker", Some("  ")).unwrap();
    assert!(s.settings().autoload.is_empty());
}

#[test]
fn presets_that_share_a_name_keep_their_own_file_edits_and_links() {
    let dir = folder("state-same-name");
    let mut s = State::open(dir.clone());
    s.save_as("Desk").unwrap();
    let presets = dir.join("presets");
    std::fs::copy(presets.join("desk.json"), presets.join("other.json")).unwrap();
    s.rescan().unwrap();
    let first = s.current().unwrap();
    s.edit_band(0, |b| b.gain = 1.0);
    s.select(first + 1);
    assert!(s.is_modified(first) && !s.is_modified(first + 1));
    s.rescan().unwrap();
    assert_eq!(s.current(), Some(first + 1));
    s.edit_band(0, |b| b.gain = 5.0);
    s.save_changes().unwrap();
    assert_eq!(s.current(), Some(first + 1));
    assert_eq!(s.entries()[first].preset.bands[0].gain, 0.0);
    s.set_autoload("speaker", Some("Desk")).unwrap();
    s.delete(first).unwrap();
    assert!(s.settings().autoload.contains_key("speaker"));
    s.delete(first).unwrap();
    assert!(s.settings().autoload.is_empty());
}

#[test]
fn a_preset_that_cannot_be_deleted_keeps_its_link() {
    let dir = folder("state-undeletable");
    let mut s = State::open(dir.clone());
    s.save_as("Desk").unwrap();
    s.set_autoload("speaker", Some("Desk")).unwrap();
    let file = dir.join("presets").join("desk.json");
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(&file).unwrap();
    assert!(s.delete(index(&s, "Desk")).unwrap_err().starts_with("Could not delete \"Desk\": "));
    assert!(s.settings().autoload.contains_key("speaker"));
}

#[test]
fn a_deleted_preset_whose_links_cannot_be_saved_says_so_and_leaves_the_list() {
    let dir = folder("state-links-kept");
    let mut s = State::open(dir.clone());
    s.save_as("Desk").unwrap();
    s.set_autoload("speaker", Some("Desk")).unwrap();
    std::fs::remove_file(dir.join("settings.json")).unwrap();
    std::fs::create_dir(dir.join("settings.json")).unwrap();
    let error = s.delete(index(&s, "Desk")).unwrap_err();
    assert!(error.starts_with("Deleted preset Desk, but could not clear output links. Could not save settings to "), "{error}");
    assert!(s.entries().iter().all(|e| e.preset.name != "Desk"));
    assert_eq!(s.current(), None);
}

#[test]
fn an_unreadable_folder_keeps_the_open_preset_and_its_edits() {
    let dir = folder("state-unreadable");
    let mut s = State::open(dir.clone());
    s.save_as("Desk").unwrap();
    s.edit_band(0, |b| b.gain = 3.0);
    std::fs::remove_dir_all(dir.join("presets")).unwrap();
    std::fs::write(dir.join("presets"), "").unwrap();
    assert!(s.rescan().is_err());
    assert_eq!(s.current(), Some(index(&s, "Desk")));
    assert!(s.errors().next().unwrap().starts_with("Could not read presets folder "));
    assert!(s.save_changes().unwrap_err().starts_with("Could not save changes: "));
    assert_eq!(s.preset().bands[0].gain, 3.0);
}

/// Two presets whose names differ in letter case only, in the order `Desk`, `desk`.
fn two_desks(tag: &str) -> (PathBuf, State) {
    let dir = folder(tag);
    let mut s = State::open(dir.clone());
    s.save_as("Desk").unwrap();
    let presets = dir.join("presets");
    let text = std::fs::read_to_string(presets.join("desk.json")).unwrap();
    std::fs::write(presets.join("other.json"), text.replace("Desk", "desk")).unwrap();
    s.rescan().unwrap();
    (dir, s)
}

#[test]
fn a_link_opens_the_preset_with_the_same_letter_case() {
    let (_, mut s) = two_desks("state-letter-case");
    s.set_autoload("speaker", Some("desk")).unwrap();
    s.set_output("speaker").unwrap();
    assert_eq!((s.current(), s.is_linked("speaker")), (Some(index(&s, "desk")), true));
    s.set_autoload("hdmi", Some("Desk")).unwrap();
    s.delete(index(&s, "desk")).unwrap();
    assert_eq!(s.settings().autoload.keys().collect::<Vec<_>>(), ["hdmi"]);
}

#[test]
fn opened_changes_when_a_copy_is_saved_but_not_when_changes_are() {
    let mut s = State::open(folder("state-opened"));
    s.save_as("Desk").unwrap();
    let desk = s.opened();
    s.edit_band(0, |b| b.gain = 2.0);
    s.save_changes().unwrap();
    s.save_as("Desk").unwrap();
    assert_eq!(s.opened(), desk);
    s.save_as("Copy").unwrap();
    assert_eq!(s.opened(), desk + 1);
    s.start_new();
    let new = s.opened();
    s.save_as("Fresh").unwrap();
    assert_eq!(s.opened(), new + 1);
}

#[test]
fn a_file_that_holds_another_preset_now_gets_neither_the_edits_nor_the_link() {
    let dir = folder("state-replaced");
    let mut s = State::open(dir.clone());
    s.save_as("Desk").unwrap();
    s.edit_band(0, |b| b.gain = 3.0);
    s.save_as("Copy").unwrap();
    open(&mut s, "Desk");
    s.edit_band(0, |b| b.gain = 6.0);
    open(&mut s, "Copy");
    let file = dir.join("presets").join("desk.json");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replace("Desk", "Other")).unwrap();
    s.rescan().unwrap();
    assert_eq!(s.errors().collect::<Vec<_>>(), ["Discarded unsaved edits for Desk because its preset file is missing or was replaced."]);
    let other = index(&s, "Other");
    assert!(!s.is_modified(other));
    s.select(other);
    s.edit_band(0, |b| b.gain = 9.0);
    std::fs::write(&file, text.replace("Desk", "Third")).unwrap();
    assert_eq!(s.link_open("speaker").unwrap_err(), "Preset Other is no longer available.");
    assert_eq!((s.current(), s.preset().bands[0].gain), (None, 9.0));
    assert_eq!(s.errors().count(), 1, "stays until the user has the folder read");
    s.rescan().unwrap();
    assert_eq!(s.errors().count(), 0);
}

#[test]
fn saving_changes_never_overwrites_another_preset_that_took_the_file() {
    let dir = folder("state-overwrite");
    let mut s = State::open(dir.clone());
    s.save_as("Desk").unwrap();
    s.edit_band(0, |b| b.gain = 3.0);
    let file = dir.join("presets").join("desk.json");
    let other = std::fs::read_to_string(&file).unwrap().replace("Desk", "Other");
    std::fs::write(&file, &other).unwrap();
    assert_eq!(s.save_changes().unwrap_err(), "Preset Desk is no longer available.");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), other);
    assert_eq!((s.current(), s.preset().bands[0].gain, s.errors().count()), (None, 3.0, 0));
    assert_eq!(s.save_changes().unwrap_err(), "Preset Desk is no longer available.");
    s.save_as("Mine").unwrap();
    assert_eq!((s.preset().bands[0].gain, s.errors().count()), (3.0, 0));
}

#[test]
fn saving_changes_does_not_bring_back_a_deleted_file() {
    let dir = folder("state-not-back");
    let mut s = State::open(dir.clone());
    s.save_as("Desk").unwrap();
    s.edit_band(0, |b| b.gain = 3.0);
    let file = dir.join("presets").join("desk.json");
    std::fs::remove_file(&file).unwrap();
    assert_eq!(s.save_changes().unwrap_err(), "Preset Desk is no longer available.");
    assert!(!file.exists());
    open(&mut s, HD600);
    assert!(s.errors().next().unwrap().starts_with("Discarded unsaved edits for Desk because "));
}

#[test]
fn edits_whose_file_went_while_a_new_preset_was_made_are_reported_once_it_is_left() {
    for save in [true, false] {
        let dir = folder(if save { "state-new-saved" } else { "state-new-left" });
        let mut s = State::open(dir.clone());
        s.save_as("Desk").unwrap();
        s.edit_band(0, |b| b.gain = 3.0);
        s.start_new();
        std::fs::remove_file(dir.join("presets").join("desk.json")).unwrap();
        s.reread().unwrap();
        assert_eq!(s.errors().count(), 0);
        if save { s.save_as("New").unwrap() } else { open(&mut s, HD600) }
        assert_eq!(s.errors().count(), 1);
    }
}

#[test]
fn leaving_an_unedited_preset_whose_file_is_gone_loses_nothing() {
    for creating in [true, false] {
        let dir = folder(if creating { "state-gone-new" } else { "state-gone" });
        let mut s = State::open(dir.clone());
        s.save_as("Desk").unwrap();
        if creating { s.start_new() }
        std::fs::remove_file(dir.join("presets").join("desk.json")).unwrap();
        s.reread().unwrap();
        open(&mut s, HD600);
        assert_eq!(s.errors().count(), 0);
    }
}

#[test]
fn a_copy_keeps_the_edits_of_a_preset_whose_file_is_gone() {
    for (tag, changed, lost) in [("same", false, 0), ("changed", true, 1)] {
        let dir = folder(&format!("state-gone-copy-{tag}"));
        let mut s = State::open(dir.clone());
        s.save_as("Desk").unwrap();
        s.edit_band(0, |b| b.gain = 3.0);
        std::fs::remove_file(dir.join("presets").join("desk.json")).unwrap();
        s.reread().unwrap();
        s.start_copy();
        if changed { s.edit_band(0, |b| b.gain = 5.0) }
        s.save_as("Mine").unwrap();
        assert_eq!(s.errors().count(), lost);
    }
}

#[test]
fn a_copy_that_takes_the_file_of_its_deleted_preset_loses_nothing() {
    let dir = folder("state-copy-same-file");
    let mut s = State::open(dir.clone());
    s.save_as("Desk").unwrap();
    s.edit_band(0, |b| b.gain = 3.0);
    s.start_copy();
    std::fs::remove_file(dir.join("presets").join("desk.json")).unwrap();
    s.save_as("Desk!").unwrap();
    assert_eq!(s.entries()[s.current().unwrap()].file(), Some("desk.json"));
    assert_eq!((s.preset().bands[0].gain, s.errors().count()), (3.0, 0));
}

#[test]
fn a_new_preset_saved_over_the_one_before_it_replaces_its_edits_without_a_report() {
    let mut s = State::open(folder("state-overwrite-edited"));
    s.save_as("Acme").unwrap();
    let preset = s.preset().clone();
    s.delete(s.current().unwrap()).unwrap();
    s.add_community("a", &preset).unwrap();
    open(&mut s, "Acme");
    s.edit_band(0, |b| b.gain = 3.0);
    s.start_new();
    s.save_as("Acme").unwrap();
    assert_eq!(s.entries()[s.current().unwrap()].catalog_id, None);
    assert_eq!((s.preset().bands[0].gain, s.errors().count()), (0.0, 0));
}

#[test]
fn cancelling_a_new_preset_still_reports_later_that_the_one_before_it_was_lost() {
    let dir = folder("state-gone-cancel");
    let mut s = State::open(dir.clone());
    s.save_as("Desk").unwrap();
    s.edit_band(0, |b| b.gain = 3.0);
    s.start_new();
    std::fs::remove_file(dir.join("presets").join("desk.json")).unwrap();
    s.reread().unwrap();
    s.cancel_new();
    assert_eq!((s.preset().bands[0].gain, s.errors().count()), (3.0, 0));
    open(&mut s, HD600);
    assert_eq!(s.errors().count(), 1);
}

#[cfg(unix)]
#[test]
fn a_file_that_may_not_be_read_is_not_overwritten() {
    use std::os::unix::fs::PermissionsExt;
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let dir = folder("state-forbidden");
    let mut s = State::open(dir.clone());
    s.save_as("Desk").unwrap();
    s.edit_band(0, |b| b.gain = 3.0);
    let file = dir.join("presets").join("desk.json");
    let before = std::fs::read_to_string(&file).unwrap();
    let allow = |mode| std::fs::set_permissions(&file, std::fs::Permissions::from_mode(mode)).unwrap();
    allow(0o000);
    let error = s.save_changes().unwrap_err();
    allow(0o600);
    assert!(error.starts_with("Could not save changes: read "), "{error}");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), before);
}

#[test]
fn saving_under_another_letter_case_counts_as_another_preset() {
    let mut s = State::open(folder("state-recase"));
    s.save_as("Desk").unwrap();
    let desk = s.opened();
    s.save_as("desk").unwrap();
    assert_eq!((s.opened(), s.preset().name.as_str()), (desk + 1, "desk"));
    assert_eq!(s.listed(Group::Saved, "").len(), 1);
}

#[test]
fn edits_of_a_deleted_file_are_reported_even_when_a_new_preset_takes_its_name() {
    let dir = folder("state-reused-file");
    let mut s = State::open(dir.clone());
    s.save_as("Desk").unwrap();
    s.edit_band(0, |b| b.gain = 3.0);
    s.start_new();
    s.save_as("Other").unwrap();
    std::fs::remove_file(dir.join("presets").join("desk.json")).unwrap();
    s.save_as("Desk!").unwrap();
    assert_eq!(s.entries()[index(&s, "Desk!")].file(), Some("desk.json"));
    s.delete(index(&s, "Other")).unwrap();
    assert!(s.errors().next().unwrap().starts_with("Discarded unsaved edits for Desk because "));
}

#[test]
fn edits_that_are_still_open_are_not_reported_as_lost() {
    let dir = folder("state-open-edits");
    let mut s = State::open(dir.clone());
    s.save_as("Desk").unwrap();
    s.edit_band(0, |b| b.gain = 3.0);
    s.save_as("Copy").unwrap();
    open(&mut s, "Desk");
    s.edit_band(0, |b| b.gain = 6.0);
    open(&mut s, "Copy");
    open(&mut s, "Desk");
    s.start_new();
    std::fs::remove_file(dir.join("presets").join("desk.json")).unwrap();
    s.rescan().unwrap();
    assert_eq!(s.errors().count(), 0);
    s.cancel_new();
    assert_eq!((s.current(), s.preset().bands[0].gain), (None, 6.0));
}

/// Lets files in the folder change while its list cannot be read.
#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_listed_still_shows_what_was_saved_and_deleted() {
    use std::os::unix::fs::PermissionsExt;
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let dir = folder("state-unlistable");
    let mut s = State::open(dir.clone());
    s.save_as("Desk").unwrap();
    s.save_as("Gone").unwrap();
    open(&mut s, "Desk");
    s.edit_band(0, |b| b.gain = 3.0);
    let allow = |mode| std::fs::set_permissions(dir.join("presets"), std::fs::Permissions::from_mode(mode)).unwrap();
    allow(0o300);
    let (saved, deleted) = (s.save_changes(), s.delete(index(&s, "Gone")));
    allow(0o700);
    assert_eq!((saved, deleted), (Ok(()), Ok(())));
    assert_eq!((s.preset().bands[0].gain, s.is_modified(index(&s, "Desk"))), (3.0, false));
    assert!(s.entries().iter().all(|e| e.preset.name != "Gone"));
    assert!(s.errors().next().unwrap().starts_with("Could not read presets folder "));
}
