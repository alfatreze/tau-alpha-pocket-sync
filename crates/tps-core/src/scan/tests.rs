use super::*;
use std::fs;

fn touch(root: &Path, rel: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, b"x").unwrap();
}

#[test]
fn classify_by_name() {
    assert_eq!(classify("A/b.MP3"), Kind::Track(Format::Mp3));
    assert_eq!(classify("A/b.flac"), Kind::Track(Format::Flac));
    assert_eq!(classify("list.m3u8"), Kind::Playlist);
    assert_eq!(classify("A/cover.JPG"), Kind::Image);
    assert_eq!(classify("A/._b.mp3"), Kind::Junk);
    assert_eq!(classify(".DS_Store"), Kind::Junk);
    assert_eq!(classify("A/b.m4a"), Kind::Unsupported("m4a".into()));
    assert_eq!(classify("A/b.OPUS"), Kind::Unsupported("opus".into()));
    assert_eq!(classify("tau-library.tdb"), Kind::TauFile);
    assert_eq!(classify("A/tau-art/cover_128.pal256.timg"), Kind::TauFile);
    assert_eq!(classify("tau-presets/12/p1.tpr"), Kind::TauFile);
    assert_eq!(classify("A/notes.txt"), Kind::Other);
    assert_eq!(classify("A/noext"), Kind::Other);
    assert_eq!(
        classify("A/.mp3"),
        Kind::Other,
        "a dot file named like an extension is not a track"
    );
}

#[test]
fn empty_card_and_missing_root() {
    let d = tempfile::tempdir().unwrap();
    let r = scan(d.path(), Limits::default());
    assert!(!r.media_root_found && r.cores.is_empty() && r.tracks() == 0);
}

#[test]
fn counts_albums_covers_unsupported_and_junk() {
    let d = tempfile::tempdir().unwrap();
    let c = d.path();
    touch(c, "Cores/alfatreze.TAU/core.json");
    fs::write(
        c.join("Cores/alfatreze.TAU/core.json"),
        br#"{"core":{"metadata":{"version":"0.7.0"}}}"#,
    )
    .unwrap();
    touch(c, "Assets/tau/common/tau-library.tdb");
    touch(c, "Assets/tau/common/Album One/01.mp3");
    touch(c, "Assets/tau/common/Album One/02.flac");
    touch(
        c,
        "Assets/tau/common/Album One/tau-art/cover_128.pal256.timg",
    );
    touch(c, "Assets/tau/common/Album One/._01.mp3");
    touch(c, "Assets/tau/common/Album Two/a.mp3");
    touch(c, "Assets/tau/common/Album Two/b.m4a");
    touch(c, "Assets/tau/common/Album Two/c.OGG");
    touch(c, "Assets/tau/common/Mixed.m3u");
    touch(c, "Assets/tau/common/Album Three/only.wav");
    let r = scan(c, Limits::default());
    assert_eq!(r.cores, [("TAU".to_string(), "0.7.0".to_string())]);
    assert!(r.media_root_found && r.index_bytes == Some(1) && !r.names_sidecar);
    assert_eq!((r.mp3, r.flac, r.playlists, r.junk), (2, 1, 1, 1));
    assert_eq!(r.albums, 2, "Album Three has no playable track");
    assert_eq!(r.albums_with_cover, 1);
    assert_eq!(r.albums_missing_cover, vec!["Album Two".to_string()]);
    assert_eq!(r.unsupported.get("m4a"), Some(&1));
    assert_eq!(r.unsupported.get("ogg"), Some(&1));
    assert_eq!(r.unsupported_total(), 3);
    assert!(!r.truncated && r.errors.is_empty());
}

#[test]
fn sidecar_folders_are_not_scanned_for_music() {
    let d = tempfile::tempdir().unwrap();
    touch(d.path(), "Assets/tau/common/tau-presets/12/leftover.mp3");
    let r = scan(d.path(), Limits::default());
    assert_eq!(r.tracks(), 0);
}

#[test]
fn limits_stop_the_scan_and_say_so() {
    let d = tempfile::tempdir().unwrap();
    for i in 0..30 {
        touch(d.path(), &format!("Assets/tau/common/A/{i:02}.mp3"));
    }
    let r = scan(
        d.path(),
        Limits {
            max_entries: 10,
            max_depth: 24,
            examples: 5,
        },
    );
    assert!(r.truncated && r.tracks() <= 10);
    let r = scan(
        d.path(),
        Limits {
            max_entries: 1000,
            max_depth: 0,
            examples: 5,
        },
    );
    assert!(
        r.truncated,
        "a folder below the depth limit is reported as truncated"
    );
}

#[test]
fn report_text_covers_the_important_cases() {
    let d = tempfile::tempdir().unwrap();
    let c = d.path();
    touch(c, "Assets/tau/common/X/1.mp3");
    touch(c, "Assets/tau/common/X/2.wma");
    let t = crate::report::render(&scan(c, Limits::default()));
    assert!(t.contains("! TAU not installed"));
    assert!(t.contains("! No library"));
    assert!(t.contains("Covers: 0 of 1"));
    assert!(t.contains("! 1 file TAU can't play (.wma)"));
    assert!(crate::report::render(&Report::default()).contains("No music folder"));
}

#[cfg(unix)]
#[test]
fn symlinks_are_never_followed() {
    let d = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    touch(outside.path(), "x/1.mp3");
    fs::create_dir_all(d.path().join("Assets/tau/common")).unwrap();
    std::os::unix::fs::symlink(outside.path(), d.path().join("Assets/tau/common/link")).unwrap();
    assert_eq!(scan(d.path(), Limits::default()).tracks(), 0);
}

fn settings(c: &Path, core: &str, bytes: &[u8]) {
    let p = c.join(format!("Saves/tau/{core}/tau-meter-settings.bin"));
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, bytes).unwrap();
}

/// A valid 8,192-byte settings file with `version` in the header of generation B (bytes 4096..4100 are the magic `TMSF`).
fn settings_file(version: u16) -> Vec<u8> {
    let mut b = vec![0u8; 8192];
    b[4096..4100].copy_from_slice(b"TMSF");
    b[4100..4102].copy_from_slice(&version.to_le_bytes());
    b
}

#[test]
fn no_settings_file_is_normal() {
    let d = tempfile::tempdir().unwrap();
    assert!(scan(d.path(), Limits::default()).settings_files.is_empty());
}

#[test]
fn settings_file_states() {
    let d = tempfile::tempdir().unwrap();
    let c = d.path();
    settings(c, "alfatreze.TAU", &settings_file(1));
    assert_eq!(
        scan(c, Limits::default()).settings_files,
        vec![("TAU".to_string(), SettingsFile::Ok)]
    );
    settings(c, "alfatreze.TAU", &[0u8; 8191]);
    assert_eq!(
        scan(c, Limits::default()).settings_files,
        vec![("TAU".to_string(), SettingsFile::WrongSize(8191))]
    );
    settings(c, "alfatreze.TAU", &[0u8; 8193]);
    assert_eq!(
        scan(c, Limits::default()).settings_files[0].1,
        SettingsFile::WrongSize(8193)
    );
    settings(c, "alfatreze.TAU", &settings_file(2));
    assert_eq!(
        scan(c, Limits::default()).settings_files[0].1,
        SettingsFile::NewerVersion,
        "a version above 1 in the second generation counts"
    );
    settings(c, "alfatreze.TAU", &[0u8; 8192]);
    assert_eq!(
        scan(c, Limits::default()).settings_files[0].1,
        SettingsFile::Ok,
        "a zero file is fine: the Pocket loads it and TAU starts from defaults"
    );
}

#[test]
fn the_diagnostics_core_has_its_own_settings_file() {
    let d = tempfile::tempdir().unwrap();
    let c = d.path();
    settings(c, "alfatreze.TAU", &settings_file(1));
    settings(c, "alfatreze.TAU Diagnostics", &[0u8; 100]);
    let r = scan(c, Limits::default());
    assert_eq!(
        r.settings_files,
        vec![
            ("TAU".to_string(), SettingsFile::Ok),
            ("TAU Diagnostics".to_string(), SettingsFile::WrongSize(100))
        ]
    );
}

#[test]
fn cue_sheets_are_counted_and_not_other_files() {
    let dir = tempfile::tempdir().unwrap();
    let album = dir.path().join("Assets/tau/common/Disc");
    std::fs::create_dir_all(&album).unwrap();
    std::fs::write(album.join("disc.flac"), b"x").unwrap();
    std::fs::write(album.join("disc.cue"), b"x").unwrap();
    std::fs::write(album.join("OTHER.CUE"), b"x").unwrap();
    std::fs::write(album.join("._disc.cue"), b"x").unwrap();
    let r = scan(dir.path(), Limits::default());
    assert_eq!((r.cue_files, r.other, r.junk), (2, 0, 1));
}

#[test]
fn tau_0_9_files_are_known_and_missing_languages_are_named() {
    for f in ["tau-lyrics.bin", "tau-lang-ja.bin", "tau-lang-OFL.txt"] {
        assert_eq!(classify(f), Kind::TauFile, "{f}");
        assert_eq!(classify(&format!("Album/{f}")), Kind::Other, "{f}");
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join(MEDIA_ROOT);
    fs::create_dir_all(&root).unwrap();
    for l in LANGUAGES.iter().filter(|l| **l != "ja") {
        fs::write(root.join(format!("tau-lang-{l}.bin")), b"x").unwrap();
    }
    fs::write(
        root.join("tau-lyrics.bin"),
        b"TLYR\x01\0\0\0\x07\0\0\0\0\0\0\0",
    )
    .unwrap();
    let core = |name: &str, version: &str, slots: &str| {
        let d = dir.path().join("Cores").join(name);
        fs::create_dir_all(&d).unwrap();
        let json = format!(r#"{{"core":{{"metadata":{{"version":"{version}"}}}}}}"#);
        fs::write(d.join("core.json"), json).unwrap();
        fs::write(d.join("data.json"), slots).unwrap();
    };
    core("alfatreze.TAU", "0.8.0", "tau-library.tdb");
    core("alfatreze.TAUTOLOGY", "9.0.0", "tau-user.bin");
    core("alfatreze.Tau Gallery", "9.0.0", "tau-user.bin");
    let r = scan(dir.path(), Limits::default());
    assert_eq!(r.languages_missing.len(), 0, "0.8 has no language files");
    assert_eq!((r.lyrics, r.other), (Some(7), 0));
    // a test build beside it: its version number does not say 0.9, its slots do
    core("alfatreze.TAU DEV 279", "0.8.0-dev.279", "tau-user.bin");
    let r = scan(dir.path(), Limits::default());
    assert_eq!(r.languages_missing, ["ja"]);
    let text = crate::report::render(&r);
    assert!(
        text.contains("  TAU: 0.8.0\n  TAU DEV 279\n"),
        "every TAU core is listed: {text}"
    );
}

#[test]
fn covers_nobody_can_make_are_not_a_task() {
    let mut r = Report {
        cores: vec![("TAU".into(), "0.8.0".into())],
        media_root_found: true,
        index_bytes: Some(1),
        albums: 23,
        albums_with_cover: 13,
        covers_to_make: Some(0),
        ..Report::default()
    };
    let text = crate::report::render(&r);
    assert!(text.contains("13 of 23 (10 albums have no picture") && text.contains("ALL GOOD"));
    r.covers_to_make = Some(4);
    let text = crate::report::render(&r);
    assert!(text.contains("4 albums have no cover") && text.contains("-> Update Library"));
}
