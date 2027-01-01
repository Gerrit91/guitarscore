use super::*;

/// A folder of its own under the system's temporary folder, removed first.
fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "gscore-settings-file-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn open_in(dir: &std::path::Path) -> (SettingsStore, Option<String>) {
    let (store, report) =
        craft_settings::SettingsStore::open_with(options_at(Location::Dir(dir.into()), Some(dir)));
    (store, report_text(&report))
}

#[test]
fn every_setting_can_be_written_as_toml_and_read_back() {
    // A field TOML cannot hold (a map with number keys, a null) would fail every save.
    let settings = Settings {
        recent_files: vec![PathBuf::from("/songs/ä song.gp")],
        pinned_recent_files: vec![PathBuf::from("/songs/pinned.gp")],
        recent_commands: vec!["line bend 1/4".into()],
        output_device: Some("Device".to_owned()),
        tuner_references: [("64-59-55-50-45-40/69".into(), 3.5)].into(),
        tuner_offsets: [(
            "64-59-55-50-45-40".into(),
            vec![0.0, -2.5, 0.0, 0.0, 0.0, 1.0],
        )]
        .into(),
        audio_input: crate::AudioInputSettings {
            device: Some("alsa:sysdefault".into()),
            name: Some("Interface".into()),
            channel: 2,
            sample_rate: Some(48_000),
            buffer_frames: Some(128),
            monitor_buffer_frames: Some(64),
            monitor_level: 2.0,
            reference_a: 442.0,
            trim_db: -6.5,
            warn_feedback: false,
        },
        hardware_loops: [(
            "a1".to_owned(),
            crate::LoopChannelSettings {
                device: Some("alsa:sysdefault".into()),
                send: vec![3, 4],
                back: vec![2],
                delay_ms: 70.5,
                delay_rate: Some(48_000),
            },
        )]
        .into(),
        update_checked_at: Some(1_764_000_000),
        ..Settings::default()
    };
    let document = toml_edit::ser::to_document(&settings).expect("TOML");
    let text = document.to_string();
    let back: Settings = toml_edit::de::from_str(&text).expect("read back");
    assert_eq!(back, settings);
    let (mut writer, mut reader) = back.audio_input.prepare_capture(2).unwrap();
    assert_eq!(
        writer.push(&[0.0, -0.5].repeat(gscore_audio::BLOCK)),
        Some(0.5)
    );
    assert_eq!(reader.read(), [-0.5; gscore_audio::BLOCK]);
    assert!(back.audio_input.prepare_capture(1).is_err());
}

#[test]
fn malformed_input_preferences_preserve_other_settings() {
    let dir = temp_dir("invalid-input");
    std::fs::write(
        dir.join(gscore_session::SETTINGS_FILE),
        "schema_version = 1\nzoom = 1.25\n[audio_input]\nchannel = 'left'\n",
    )
    .unwrap();
    let (store, problem) = open_in(&dir);
    assert_eq!(store.get().zoom, 1.25);
    assert_eq!(
        store.get().audio_input,
        crate::AudioInputSettings::default()
    );
    assert!(problem.is_some());
}

#[test]
fn a_setting_file_from_before_installs_existed_still_offers_them() {
    let settings: Settings = toml_edit::de::from_str("zoom = 1.0\n").expect("read back");
    assert!(
        settings.install_updates,
        "a missing field takes Settings::default(), not bool::default()"
    );
}

#[test]
fn the_old_settings_file_is_imported_value_by_value() {
    let dir = temp_dir("import");
    let mut old = serde_json::to_value(Settings {
        zoom: 1.5,
        recent_files: vec![PathBuf::from("/songs/a.gp")],
        ..Settings::default()
    })
    .unwrap();
    // One value that does not fit, and a null where `None` was written.
    old["music_font"] = serde_json::json!(12);
    old["soundfont_path"] = serde_json::Value::Null;
    let legacy = dir.join(gscore_session::LEGACY_SETTINGS_FILE);
    std::fs::write(&legacy, serde_json::to_vec(&old).unwrap()).unwrap();

    let (mut store, problem) = open_in(&dir);
    let settings = store.get().clone();
    assert_eq!(settings.zoom, 1.5);
    assert_eq!(settings.recent_files, vec![PathBuf::from("/songs/a.gp")]);
    assert_eq!(settings.music_font, Settings::default().music_font);
    assert!(
        problem
            .as_deref()
            .is_some_and(|text| text.contains("music_font")),
        "{problem:?}"
    );
    store.flush().unwrap();
    // The new file is written; the old one stays for an older build.
    assert!(dir.join(gscore_session::SETTINGS_FILE).is_file());
    assert!(legacy.is_file());
    // The next start reads `config.toml`.
    let (store, problem) = open_in(&dir);
    assert_eq!(store.get().zoom, 1.5);
    assert_eq!(problem, None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_old_file_that_is_not_json_is_not_imported() {
    let dir = temp_dir("not-json");
    std::fs::write(dir.join(gscore_session::LEGACY_SETTINGS_FILE), b"{ broken").unwrap();
    let (store, _) = open_in(&dir);
    assert_eq!(store.get(), &Settings::default());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_bad_value_resets_only_itself_and_a_broken_file_is_kept_aside() {
    let dir = temp_dir("repair");
    let path = dir.join(gscore_session::SETTINGS_FILE);
    std::fs::write(
        &path,
        "schema_version = 1\nzoom = 1.25\nmusic_font = 7\nrecent_files = [\"/songs/b.gp\"]\n",
    )
    .unwrap();
    let (store, problem) = open_in(&dir);
    assert_eq!(store.get().zoom, 1.25);
    assert_eq!(store.get().recent_files, vec![PathBuf::from("/songs/b.gp")]);
    assert_eq!(store.get().music_font, Settings::default().music_font);
    assert!(problem.is_some_and(|text| text.contains("music_font")));
    drop(store);

    std::fs::write(&path, "this is [ not toml").unwrap();
    let (_store, problem) = open_in(&dir);
    let problem = problem.expect("told");
    assert!(problem.contains("kept as"), "{problem}");
    let kept = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(Result::ok)
        .any(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("config.broken-")
        });
    assert!(kept, "the damaged file is kept");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_from_a_newer_build_is_never_overwritten() {
    let dir = temp_dir("newer");
    let path = dir.join(gscore_session::SETTINGS_FILE);
    let newer = "schema_version = 99\nzoom = 2.0\n";
    std::fs::write(&path, newer).unwrap();
    let (mut store, problem) = open_in(&dir);
    assert!(problem.is_some_and(|text| text.contains("not be saved")));
    store.update(|settings| settings.zoom = 0.5);
    assert!(store.flush().is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), newer);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_settings_file_from_before_pinned_recent_files_opens_as_before() {
    let dir = temp_dir("before-pins");
    std::fs::write(
        dir.join(gscore_session::SETTINGS_FILE),
        "schema_version = 1\nzoom = 1.25\nrecent_files = [\"/songs/b.gp\", \"/songs/a.gp\"]\n",
    )
    .unwrap();
    let (store, problem) = open_in(&dir);
    assert_eq!(problem, None);
    assert_eq!(
        store.get().recent_files,
        vec![PathBuf::from("/songs/b.gp"), PathBuf::from("/songs/a.gp")]
    );
    assert!(store.get().pinned_recent_files.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pinned_and_unpinned_recent_files_from_two_instances_are_merged() {
    let dir = temp_dir("merge-recent");
    let (mut first, _) = open_in(&dir);
    first.flush().unwrap();
    let (mut second, _) = open_in(&dir);
    let a = PathBuf::from("/songs/a.gp");
    let b = PathBuf::from("/songs/b.gp");
    let c = PathBuf::from("/songs/c.gp");
    let d = PathBuf::from("/songs/d.gp");
    first.update(|settings| {
        settings.add_recent(a.clone());
        settings.set_recent_pinned(&a, true);
        settings.add_recent(c.clone());
    });
    first.flush().unwrap();
    second.update(|settings| {
        settings.add_recent(b.clone());
        settings.set_recent_pinned(&b, true);
        settings.add_recent(d.clone());
    });
    second.flush().unwrap();
    let (store, _) = open_in(&dir);
    let settings = store.get();
    assert_eq!(settings.pinned_recent_files.len(), 2);
    assert!(settings.pinned_recent_files.contains(&a));
    assert!(settings.pinned_recent_files.contains(&b));
    assert_eq!(settings.recent_files.len(), 2);
    assert!(settings.recent_files.contains(&c));
    assert!(settings.recent_files.contains(&d));
    assert!(!settings.recent_files.contains(&a));
    assert!(!settings.recent_files.contains(&b));
    drop(store);
    // An unpin in one instance stays unpinned after merging with the other's file.
    let (mut third, _) = open_in(&dir);
    third.update(|settings| settings.set_recent_pinned(&b, false));
    third.flush().unwrap();
    let (store, _) = open_in(&dir);
    assert_eq!(store.get().pinned_recent_files, vec![a]);
    assert_eq!(store.get().recent_files.first(), Some(&b));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_pinned_while_another_app_runs_goes_after_the_pinned_ones() {
    let dir = temp_dir("pin-order");
    let pin = |store: &mut SettingsStore, name: &str| {
        store.update(|settings| settings.set_recent_pinned(&PathBuf::from(name), true));
        store.flush().unwrap();
    };
    let (mut first, _) = open_in(&dir);
    pin(&mut first, "/songs/a.gp");
    pin(&mut first, "/songs/b.gp");
    let (mut second, _) = open_in(&dir);
    second.update(|settings| settings.add_recent(PathBuf::from("/songs/x.gp")));
    second.flush().unwrap();
    pin(&mut first, "/songs/c.gp");
    let (store, _) = open_in(&dir);
    let names = ["/songs/a.gp", "/songs/b.gp", "/songs/c.gp"].map(PathBuf::from);
    assert_eq!(store.get().pinned_recent_files, names);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn saved_tones_from_two_instances_are_both_kept() {
    let dir = temp_dir("merge");
    let (mut first, _) = open_in(&dir);
    first.flush().unwrap();
    let (mut second, _) = open_in(&dir);
    let preset = |name: &str| crate::settings::ChainPreset {
        name: name.to_owned(),
        kind: "electric".to_owned(),
        sound: crate::settings::StringSound::default(),
        chain: crate::chain_settings::ChainSetting::default(),
        engine: String::new(),
    };
    first.update(|settings| settings.string_presets.push(preset("Mine")));
    first.flush().unwrap();
    second.update(|settings| settings.string_presets.push(preset("Theirs")));
    second.flush().unwrap();
    let (store, _) = open_in(&dir);
    let names: Vec<&str> = store
        .get()
        .string_presets
        .iter()
        .map(|preset| preset.name.as_str())
        .collect();
    assert!(
        names.contains(&"Mine") && names.contains(&"Theirs"),
        "{names:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn old_shortcuts_and_a_keymap_file_become_the_shortcuts() {
    use gscore_edit::{ActionId, Chord, Keymap};
    let dir = temp_dir("shortcuts");
    let mut old = serde_json::to_value(Settings::default()).unwrap();
    old["shortcut_overrides"] = serde_json::json!([{ "action": "copy", "keys": ["ctrl+k"] }]);
    old["keymap_path"] = serde_json::Value::Null;
    std::fs::write(
        dir.join(gscore_session::LEGACY_SETTINGS_FILE),
        serde_json::to_vec(&old).unwrap(),
    )
    .unwrap();
    // A whole keymap: what it leaves out has no key; the editor's changes go on top.
    std::fs::write(
        dir.join(gscore_session::LEGACY_KEYMAP_FILE),
        "ctrl+z = undo\nF5 = play_pause\nctrl+c = copy\n",
    )
    .unwrap();
    let (mut store, problem) = open_in(&dir);
    assert_eq!(problem, None);
    let mut keymap = Keymap::default();
    store.get().apply_shortcuts(&mut keymap).unwrap();
    let chord = |text| Chord::parse(text).unwrap();
    assert_eq!(keymap.keys_for(ActionId::Copy), [chord("Cmd+K")]);
    assert_eq!(keymap.keys_for(ActionId::PlayPause), [chord("F5")]);
    assert!(keymap.keys_for(ActionId::Cut).is_empty());
    store.flush().unwrap();
    // Written as the new list, and the old keys are not kept as unknown ones.
    let text = std::fs::read_to_string(dir.join(gscore_session::SETTINGS_FILE)).unwrap();
    assert!(text.contains("command = \"copy\", keys = [\"Cmd+K\"]"));
    assert!(!text.contains("shortcut_overrides") && !text.contains("keymap_path"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_keymap_file_alone_is_imported_too() {
    let dir = temp_dir("keymap-only");
    std::fs::write(
        dir.join(gscore_session::LEGACY_KEYMAP_FILE),
        "F5 = play_pause\n",
    )
    .unwrap();
    let (store, _) = open_in(&dir);
    assert!(!store.get().shortcuts.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn closing_the_last_tab_takes_the_last_file_out_of_the_file() {
    let dir = std::env::temp_dir().join(format!("gscore-last-file-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let open = || SettingsStore::open_with(options_at(Location::Dir(dir.clone()), None)).0;
    let file = PathBuf::from("/tabs/a.mid");
    let mut store = open();
    let mut settings = store.get().clone();
    settings.open_files = vec![file.clone()];
    settings.active_file = Some(file.clone());
    settings.last_file = Some(file.clone());
    store.set(settings.clone());
    store.flush().unwrap();
    drop(store);
    let mut store = open();
    assert_eq!(store.get().last_file, Some(file));
    settings.open_files.clear();
    settings.active_file = None;
    settings.last_file = None;
    store.set(settings);
    store.flush().unwrap();
    drop(store);
    let read = open().get().clone();
    assert!(read.open_files.is_empty());
    assert_eq!((read.active_file, read.last_file), (None, None));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_note_spacing_is_remembered_and_an_unknown_one_is_the_normal_one() {
    use gscore_layout::NoteSpacing;
    for step in NoteSpacing::ALL {
        let mut view = crate::state::ViewState::default();
        view.note_spacing = step;
        let mut again = crate::state::ViewState::default();
        Settings::from_view(&view).apply_to_view(&mut again);
        assert_eq!(again.note_spacing, step);
    }
    let dir = temp_dir("spacing");
    let path = dir.join(gscore_session::SETTINGS_FILE);
    std::fs::write(
        &path,
        "schema_version = 1\nnote_spacing = \"airy\"\npractice_note_spacing = \"airy\"\n",
    )
    .unwrap();
    let (store, _) = open_in(&dir);
    let mut view = crate::state::ViewState::default();
    store.get().apply_to_view(&mut view);
    assert_eq!(view.note_spacing, NoteSpacing::Normal);
    let mut settings = store.get().clone();
    settings.sanitize();
    assert!(settings.practice_note_spacing.is_empty(), "none chosen");
    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}
