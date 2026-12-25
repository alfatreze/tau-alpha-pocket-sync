//! Needs the wasm: `cargo build -p tps-plugin --target wasm32-wasip1 --release` (CI does this first).

use extism::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

fn wasm_path() -> PathBuf {
    if let Ok(p) = std::env::var("TPS_WASM") {
        return PathBuf::from(p);
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/wasm32-wasip1/release/tps_plugin.wasm")
}

struct Run {
    plugin: Plugin,
    log: Arc<Mutex<String>>,
    urls: Arc<Mutex<Vec<String>>>,
    _card: tempfile::TempDir,
    _host: tempfile::TempDir,
}

fn touch(root: &Path, rel: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, b"x").unwrap();
}

fn load(fill: impl Fn(&Path)) -> Run {
    let wasm = wasm_path();
    assert!(
        wasm.exists(),
        "build the plugin first: cargo build -p tps-plugin --target wasm32-wasip1 --release ({})",
        wasm.display()
    );
    let card = tempfile::tempdir().unwrap();
    let host = tempfile::tempdir().unwrap();
    fill(card.path());
    let log = Arc::new(Mutex::new(String::new()));
    let urls = Arc::new(Mutex::new(Vec::new()));
    // The same two mounts the real hosts give a plugin: the card as `pocket`, a private desktop folder as `host`.
    let manifest = Manifest::new([Wasm::file(wasm)])
        .with_allowed_path(card.path().to_string_lossy().to_string(), "pocket")
        .with_allowed_path(host.path().to_string_lossy().to_string(), "host");
    let plugin = PluginBuilder::new(manifest)
        .with_wasi(true)
        .with_function(
            "print_msg",
            [PTR],
            [PTR],
            UserData::new(log.clone()),
            |plugin: &mut CurrentPlugin,
             inputs: &[Val],
             out: &mut [Val],
             ud: UserData<Arc<Mutex<String>>>| {
                let s: String = plugin.memory_get_val(&inputs[0])?;
                let shared = ud.get()?;
                shared.lock().unwrap().lock().unwrap().push_str(&s);
                out[0] = Val::I64(0); // the plugin ABI declares an offset result; a print has nothing to return
                Ok(())
            },
        )
        .with_function(
            "open_url",
            [PTR],
            [PTR],
            UserData::new(urls.clone()),
            |plugin: &mut CurrentPlugin,
             inputs: &[Val],
             out: &mut [Val],
             ud: UserData<Arc<Mutex<Vec<String>>>>| {
                let s: String = plugin.memory_get_val(&inputs[0])?;
                let shared = ud.get()?;
                shared.lock().unwrap().lock().unwrap().push(s);
                out[0] = Val::I64(0);
                Ok(())
            },
        )
        .build()
        .expect("the plugin loads");
    Run {
        plugin,
        log,
        urls,
        _card: card,
        _host: host,
    }
}

fn answer(run: &mut Run, value: &str) -> String {
    answer_to(run, "main", value)
}

fn answer_to(run: &mut Run, name: &str, value: &str) -> String {
    let msg = serde_json::json!({"Answer": {"name": name, "value": value}}).to_string();
    run.plugin
        .call::<&str, String>("handle_response", &msg)
        .expect("handle_response")
}

#[test]
fn start_shows_the_menu() {
    let mut run = load(|_| {});
    let out: String = run.plugin.call("start", "").unwrap();
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["Choice"]["name"], "main");
    let choices: Vec<_> = v["Choice"]["choices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        choices,
        [
            "Check the card (read only)",
            "Rebuild the library (shows the plan first)",
            "Favorites and playlists",
            "↗ Get Tau Omega"
        ]
    );
    assert!(
        run.log
            .lock()
            .unwrap()
            .contains("Nothing is written without your OK")
    );
}

#[test]
fn check_reports_the_card_and_nudges_to_omega() {
    let mut run = load(|c| {
        touch(c, "Assets/tau/common/Album/01.mp3");
        touch(c, "Assets/tau/common/Album/02.m4a");
    });
    let out = answer(&mut run, "Check the card (read only)");
    assert!(out.contains("Choice"), "the menu comes back");
    let log = run.log.lock().unwrap().clone();
    assert!(log.contains("1 track (1 MP3, 0 FLAC), 1 album"), "{log}");
    assert!(log.contains("! No library"), "{log}");
    assert!(log.contains("! 1 file TAU can't play (.m4a)"), "{log}");
    assert!(log.contains("Get Tau Omega"), "{log}");
}

#[test]
fn check_warns_about_a_settings_file_the_pocket_would_refuse() {
    let mut run = load(|c| {
        touch(c, "Assets/tau/common/Album/01.mp3");
        let p = c.join("Saves/tau/alfatreze.TAU/tau-meter-settings.bin");
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, vec![0u8; 8191]).unwrap();
    });
    answer(&mut run, "Check the card (read only)");
    let log = run.log.lock().unwrap().clone();
    assert!(
        log.contains("! settings file is 8191 bytes, not 8192: TAU will not start"),
        "{log}"
    );
    assert!(
        log.contains("-> delete Saves/tau/alfatreze.TAU/tau-meter-settings.bin"),
        "{log}"
    );
}

#[test]
fn check_is_quiet_about_a_good_settings_file_and_never_touches_it() {
    let mut run = load(|c| {
        touch(c, "Assets/tau/common/Album/01.mp3");
        let p = c.join("Saves/tau/alfatreze.TAU/tau-meter-settings.bin");
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, vec![0u8; 8192]).unwrap();
    });
    let before = walk(run._card.path());
    let file = run
        ._card
        .path()
        .join("Saves/tau/alfatreze.TAU/tau-meter-settings.bin");
    let bytes = fs::read(&file).unwrap();
    answer(&mut run, "Check the card (read only)");
    let log = run.log.lock().unwrap().clone();
    assert!(log.contains("Settings: meter settings file ok"), "{log}");
    assert!(!log.contains("TAU will not start"), "{log}");
    assert_eq!(walk(run._card.path()), before);
    assert_eq!(fs::read(&file).unwrap(), bytes);
}

#[test]
fn the_card_is_never_written() {
    let mut run = load(|c| touch(c, "Assets/tau/common/A/1.mp3"));
    let before: Vec<_> = walk(run._card.path());
    answer(&mut run, "Check the card (read only)");
    assert_eq!(walk(run._card.path()), before);
}

fn walk(root: &Path) -> Vec<String> {
    let mut v = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            v.push(format!(
                "{}:{}",
                p.strip_prefix(root).unwrap().display(),
                e.metadata().unwrap().len()
            ));
            if p.is_dir() {
                stack.push(p);
            }
        }
    }
    v.sort();
    v
}

#[test]
fn omega_item_opens_the_releases_page() {
    let mut run = load(|_| {});
    answer(&mut run, "↗ Get Tau Omega");
    assert_eq!(
        run.urls.lock().unwrap().as_slice(),
        ["https://github.com/alfatreze/Tau-Omega/releases/latest"]
    );
}

#[test]
fn both_kill_encodings_end_the_run() {
    let mut run = load(|_| {});
    for kill in ["\"Kill\"", "{\"Kill\":{}}"] {
        let out: String = run.plugin.call("handle_response", kill).unwrap();
        assert_eq!(out, "\"Exit\"", "{kill}");
    }
}

#[test]
fn an_unknown_answer_shows_the_menu_again() {
    let mut run = load(|_| {});
    assert!(answer(&mut run, "nonsense").contains("Choice"));
}

// ---- Rebuild the library ----

fn syncsafe(n: usize) -> [u8; 4] {
    [
        (n >> 21) as u8 & 127,
        (n >> 14) as u8 & 127,
        (n >> 7) as u8 & 127,
        n as u8 & 127,
    ]
}

/// A tiny valid MP3: an ID3v2.3 tag and silent frames.
fn mp3(title: &str, artist: &str, album: &str) -> Vec<u8> {
    let mut frames = Vec::new();
    for (id, t) in [("TIT2", title), ("TPE1", artist), ("TALB", album)] {
        let mut body = vec![3u8];
        body.extend_from_slice(t.as_bytes());
        frames.extend_from_slice(id.as_bytes());
        frames.extend_from_slice(&syncsafe(body.len()));
        frames.extend_from_slice(&[0, 0]);
        frames.extend(body);
    }
    let mut out = b"ID3\x03\x00\x00".to_vec();
    out.extend_from_slice(&syncsafe(frames.len()));
    out.extend(frames);
    for _ in 0..40 {
        out.extend_from_slice(&[0xff, 0xfb, 0x90, 0x64]);
        out.extend(std::iter::repeat_n(0u8, 413));
    }
    out
}

fn music(card: &Path) {
    for (dir, n, title, artist) in [
        ("Album One", 2, "Song", "Ann"),
        ("Album Two", 1, "Tune", "Bob"),
    ] {
        for i in 1..=n {
            let p = card.join(format!("Assets/tau/common/{dir}/{i:02} t.mp3"));
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, mp3(&format!("{title} {i}"), artist, dir)).unwrap();
        }
    }
}

const INDEX: &str = "Assets/tau/common/tau-library.tdb";
const REBUILD: &str = "Rebuild the library (shows the plan first)";
const CHECK: &str = "Check the card (read only)";

#[test]
fn rebuild_shows_a_plan_and_writes_nothing_until_confirmed() {
    let mut run = load(music);
    let before = walk(run._card.path());
    let out = answer(&mut run, REBUILD);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["Choice"]["name"], "confirm");
    let log = run.log.lock().unwrap().clone();
    assert!(log.contains("none -> 3 tracks, 2 albums"), "{log}");
    assert_eq!(walk(run._card.path()), before, "the plan wrote something");
    let out = answer_to(&mut run, "confirm", "Cancel");
    assert!(out.contains("\"main\""));
    assert_eq!(walk(run._card.path()), before, "cancel wrote something");
}

#[test]
fn confirming_writes_the_same_library_as_the_native_build() {
    let mut run = load(music);
    answer(&mut run, REBUILD);
    answer_to(&mut run, "confirm", "Write now");
    let log = run.log.lock().unwrap().clone();
    assert!(log.contains("Library: 3 tracks, 2 albums"), "{log}");
    let wasm = fs::read(run._card.path().join(INDEX)).expect("the plugin wrote the index");
    // The same music, built natively: the WebAssembly build must give the same bytes.
    let native = tempfile::tempdir().unwrap();
    music(native.path());
    tps_core::rebuild::run(native.path()).unwrap();
    assert_eq!(wasm, fs::read(native.path().join(INDEX)).unwrap());
    // The music itself was not touched.
    let tracks: Vec<_> = walk(run._card.path())
        .into_iter()
        .filter(|e| e.contains(".mp3"))
        .collect();
    assert_eq!(tracks.len(), 3);
}

#[test]
fn rebuild_without_a_tau_folder_says_so_and_writes_nothing() {
    let mut run = load(|_| {});
    let out = answer(&mut run, REBUILD);
    assert!(out.contains("\"main\""), "back to the menu");
    assert!(
        run.log
            .lock()
            .unwrap()
            .contains("There is no Assets/tau/common folder")
    );
    assert!(walk(run._card.path()).is_empty());
}

// ---- Album covers ----

fn jpeg(w: u16, h: u16) -> Vec<u8> {
    let data: Vec<u8> = (0..h)
        .flat_map(|y| (0..w).flat_map(move |x| [(x * 4) as u8, 200, (y * 4) as u8]))
        .collect();
    let mut out = Vec::new();
    jpeg_encoder::Encoder::new(&mut out, 90)
        .encode(&data, w, h, jpeg_encoder::ColorType::Rgb)
        .unwrap();
    out
}

fn music_with_covers(card: &Path) {
    music(card);
    fs::write(
        card.join("Assets/tau/common/Album One/cover.jpg"),
        jpeg(64, 48),
    )
    .unwrap();
}

const SIDECAR: &str = "Assets/tau/common/Album One/tau-art/cover_128.pal256.timg";

#[test]
fn rebuild_includes_the_covers_and_matches_the_native_build() {
    let mut run = load(music_with_covers);
    answer(&mut run, REBUILD);
    let plan_log = run.log.lock().unwrap().clone();
    assert!(
        plan_log.contains("1 to make"),
        "the plan names the covers: {plan_log}"
    );
    answer_to(&mut run, "confirm", "Write now");
    let log = run.log.lock().unwrap().clone();
    assert!(log.contains("Library: 3 tracks"), "{log}");
    assert!(log.contains("Covers: 1 written"), "{log}");
    let (wasm_cover, wasm_index) = (
        fs::read(run._card.path().join(SIDECAR)).unwrap(),
        fs::read(run._card.path().join(INDEX)).unwrap(),
    );
    let native = tempfile::tempdir().unwrap();
    music_with_covers(native.path());
    tps_core::library::run(native.path(), &mut |_, _| {}, false, native.path()).unwrap();
    assert_eq!(wasm_cover, fs::read(native.path().join(SIDECAR)).unwrap());
    assert_eq!(wasm_index, fs::read(native.path().join(INDEX)).unwrap());
}

#[test]
fn a_name_the_pocket_cannot_open_can_be_renamed_with_a_backup_in_the_host_folder() {
    let mut run = load(|c| {
        music(c);
        fs::write(
            c.join("Assets/tau/common/Album One/Łódź.mp3"),
            mp3("Lodz", "Ann", "Album One"),
        )
        .unwrap();
    });
    let out = answer(&mut run, REBUILD);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    let choices: Vec<String> = v["Choice"]["choices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        choices,
        ["Rename 1 and write", "Skip those files and write", "Cancel"]
    );
    let log = run.log.lock().unwrap().clone();
    assert!(log.contains("1 file name can't be opened"), "{log}");
    answer_to(&mut run, "confirm", "Rename 1 and write");
    let log = run.log.lock().unwrap().clone();
    assert!(log.contains("Renamed: 1 name"), "{log}");
    let card = run._card.path().join("Assets/tau/common/Album One");
    assert!(card.join("Lódz.mp3").is_file() && !card.join("Łódź.mp3").exists());
    assert!(
        fs::read_dir(run._host.path().join("tau-backups"))
            .unwrap()
            .count()
            > 0,
        "the backup is in the host folder"
    );
    assert!(
        !walk(run._card.path())
            .iter()
            .any(|e| e.contains("tau-backups")),
        "no backup on the card"
    );
}

#[test]
fn skipping_leaves_the_file_alone() {
    let mut run = load(|c| {
        music(c);
        fs::write(
            c.join("Assets/tau/common/Album One/Łódź.mp3"),
            mp3("Lodz", "Ann", "Album One"),
        )
        .unwrap();
    });
    answer(&mut run, REBUILD);
    answer_to(&mut run, "confirm", "Skip those files and write");
    let card = run._card.path().join("Assets/tau/common/Album One");
    assert!(card.join("Łódź.mp3").is_file());
    assert!(fs::read(run._card.path().join(INDEX)).is_ok());
    assert!(run.log.lock().unwrap().contains("Library: 3 tracks"));
}

/// A Tau core on the card the way Tau Omega's own tests mock one: a core folder with a library slot, and its ROM with the version stamp.
fn tau_core(card: &Path, version: &str, marker_reads: Option<u64>) {
    let core = card.join("Cores/alfatreze.TAU");
    fs::create_dir_all(&core).unwrap();
    fs::create_dir_all(card.join("Assets/tau/alfatreze.TAU")).unwrap();
    fs::write(
        core.join("core.json"),
        format!(r#"{{"core":{{"metadata":{{"author":"alfatreze","shortname":"TAU","version":"{version}","platform_ids":["tau"]}}}}}}"#),
    )
    .unwrap();
    fs::write(
        core.join("data.json"),
        r#"{"data":{"data_slots":[{"id":5,"filename":"tau-library.tdb","parameters":"0x1000000"}]}}"#,
    )
    .unwrap();
    let mut rom = vec![0u8; 64];
    rom.extend_from_slice(format!("TAUVER:{version}+abc1234").as_bytes());
    rom.resize(rom.len() + 48, 0);
    fs::write(card.join("Assets/tau/alfatreze.TAU/tau.rom"), rom).unwrap();
    if let Some(n) = marker_reads {
        fs::write(
            core.join("tau-compat.json"),
            format!(r#"{{"schema":2,"packages":[{{"layout":[{{"path":"Assets/tau/common/tau-library.tdb","role":"generated","format":{{"name":"tau-library","version":{n}}}}}]}}]}}"#),
        )
        .unwrap();
    }
}

/// A FLAC album of one file with a two-track cue sheet (a stream header only: enough for the tag reader).
fn cue_album(card: &Path) {
    let mut info = vec![0u8; 34];
    let packed: u64 = (44_100u64 << 44) | (1u64 << 41) | (15u64 << 36) | (44_100u64 * 240);
    info[10..18].copy_from_slice(&packed.to_be_bytes());
    let mut f = b"fLaC".to_vec();
    f.push(0x80);
    f.extend_from_slice(&34u32.to_be_bytes()[1..]);
    f.extend_from_slice(&info);
    f.extend_from_slice(&[0xff, 0xf8, 0, 0]);
    let dir = card.join("Assets/tau/common/Cue Album");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("Album.flac"), f).unwrap();
    fs::write(
        dir.join("Album.cue"),
        "FILE \"Album.flac\" WAVE\r\n  TRACK 01 AUDIO\r\n    INDEX 01 00:00:00\r\n  TRACK 02 AUDIO\r\n    INDEX 01 01:00:00\r\n",
    )
    .unwrap();
}

/// A card whose library is version 2 (cue tracks or chapters) while a stable 0.7.5 core, which reads version 1 only, is installed.
fn cue_card(card: &Path) {
    music(card);
    tau_core(card, "0.7.5", None);
    tps_core::rebuild::run(card).unwrap();
    let path = card.join(INDEX);
    let mut b = fs::read(&path).unwrap();
    b[4..6].copy_from_slice(&2u16.to_le_bytes());
    fs::write(&path, b).unwrap();
    touch(card, "Assets/tau/common/Album One/album.cue");
}

fn index_version_and_tracks(card: &Path) -> (u16, u16) {
    let version = tps_core::rebuild::index_info(&card.join("Assets/tau/common"))
        .unwrap()
        .version;
    let tracks = tps_core::rebuild::plan(card)
        .unwrap()
        .current_tracks
        .unwrap();
    (version, tracks)
}

#[test]
fn check_shows_cue_data_and_offers_the_rebuild() {
    let mut run = load(|c| {
        cue_card(c);
        tau_core(c, "0.8.0", None);
    });
    answer(&mut run, CHECK);
    let log = run.log.lock().unwrap().clone();
    assert!(log.contains("Library: there (v2, 0 chapters)"), "{log}");
    assert!(log.contains("Cue: 1 sheet"), "{log}");
    assert!(!log.contains("Rebuild is off"), "{log}");
}

#[test]
fn rebuild_refuses_to_replace_a_cue_library_while_a_core_reads_version_1_only() {
    let mut run = load(cue_card);
    let before = walk(run._card.path());
    let index = fs::read(run._card.path().join(INDEX)).unwrap();
    let out = answer(&mut run, REBUILD);
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["Choice"]["name"], "main", "no confirmation is offered");
    let log = run.log.lock().unwrap().clone();
    assert!(log.contains("Nothing will be written"), "{log}");
    assert!(
        log.contains("alfatreze.TAU"),
        "the core that blocks it is named: {log}"
    );
    // Even a confirmation sent anyway (a stale host) writes nothing.
    answer_to(&mut run, "confirm", "Write now");
    let log = run.log.lock().unwrap().clone();
    assert!(log.contains("Nothing was written"), "{log}");
    assert_eq!(walk(run._card.path()), before);
    assert_eq!(fs::read(run._card.path().join(INDEX)).unwrap(), index);
}

#[test]
fn rebuild_writes_the_cue_index_when_every_core_reads_it() {
    let mut run = load(|c| {
        music(c);
        cue_album(c);
        tau_core(c, "0.8.0-dev.1", Some(2));
    });
    answer(&mut run, REBUILD);
    let plan = run.log.lock().unwrap().clone();
    assert!(plan.contains("version 2"), "{plan}");
    answer_to(&mut run, "confirm", "Write now");
    let (version, tracks) = index_version_and_tracks(run._card.path());
    assert_eq!(version, 2);
    assert_eq!(tracks, 5, "3 mp3 tracks and the 2 cue tracks");
}

#[test]
fn rebuild_writes_a_plain_index_on_a_card_with_a_version_1_core() {
    let mut run = load(|c| {
        music(c);
        cue_album(c);
        tau_core(c, "0.7.5", None);
    });
    answer(&mut run, REBUILD);
    let plan = run.log.lock().unwrap().clone();
    assert!(plan.contains("plain"), "{plan}");
    answer_to(&mut run, "confirm", "Write now");
    let (version, tracks) = index_version_and_tracks(run._card.path());
    assert_eq!(version, 1);
    assert_eq!(tracks, 4, "the cue album is one plain track");
}

const USER: &str = "Saves/tau/alfatreze.TAU/tau-user.bin";

/// The user file Tau Alpha's reference made for the example library `old.tdb`, put on a card whose music is that library's.
fn user_card(card: &Path) {
    let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tps-core/tests/golden/user_state");
    let common = card.join("Assets/tau/common");
    fs::create_dir_all(card.join("Cores/alfatreze.TAU")).unwrap();
    for f in ["Alpha/01 One.mp3", "New/09 Added.mp3"] {
        fs::create_dir_all(common.join(f).parent().unwrap()).unwrap();
        fs::write(common.join(f), mp3(f, "Test", "Album")).unwrap();
    }
    fs::copy(golden.join("old.tdb"), common.join("tau-library.tdb")).unwrap();
    fs::create_dir_all(card.join(USER).parent().unwrap()).unwrap();
    fs::copy(golden.join("before.bin"), card.join(USER)).unwrap();
}

#[test]
fn a_rebuild_carries_the_favorites_over_inside_the_real_plugin() {
    let mut run = load(user_card);
    let before = fs::read(run._card.path().join(USER)).unwrap();
    answer(&mut run, REBUILD);
    let log = run.log.lock().unwrap().clone();
    assert!(log.contains("Favorites in TAU: carried over"), "{log}");
    assert_eq!(before, fs::read(run._card.path().join(USER)).unwrap());
    answer_to(&mut run, "confirm", "Write now");
    let log = run.log.lock().unwrap().clone();
    assert!(
        log.contains("DONE") && !log.contains("not carried over"),
        "{log}"
    );
    let common = run._card.path().join("Assets/tau/common");
    let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tps-core/tests/golden/user_state");
    let after = fs::read(run._card.path().join(USER)).unwrap();
    assert_ne!(before, after);
    assert_eq!(
        Some(after),
        tps_core::user_state::rebase_file(
            &before,
            &fs::read(golden.join("old.tdb")).unwrap(),
            &fs::read(common.join("tau-library.tdb")).unwrap()
        )
    );
    let backup = walk(&run._host.path().join("tau-backups"));
    assert!(
        backup.iter().any(|f| f.contains("tau-user.bin:131072"))
            && backup.iter().any(|f| f.contains(".tdb:")),
        "{backup:?}"
    );
    answer(&mut run, CHECK);
    let log = run.log.lock().unwrap().clone();
    assert!(!log.contains("wait for a sync"), "{log}");
}

/// Sends the item that starts with `start`, under the name the plugin gave its question, like a host does.
fn pick(run: &mut Run, screen: &str, start: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(screen).unwrap();
    let c = &v["Choice"];
    let items = c["choices"]
        .as_array()
        .unwrap_or_else(|| panic!("{screen}"));
    let hit = items
        .iter()
        .map(|i| i.as_str().unwrap())
        .find(|i| i.starts_with(start))
        .unwrap_or_else(|| panic!("no {start}: {screen}"));
    answer_to(run, c["name"].as_str().unwrap(), hit)
}

fn typed(run: &mut Run, screen: &str, text: &str) -> String {
    let v: serde_json::Value = serde_json::from_str(screen).unwrap();
    let name = v["Text"]["name"]
        .as_str()
        .unwrap_or_else(|| panic!("{screen}"));
    answer_to(run, name, text)
}

#[test]
fn a_playlist_is_made_and_undone_inside_the_real_plugin() {
    let golden = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tps-core/tests/golden/user_state");
    let mut run = load(|c| {
        user_card(c);
        fs::copy(
            golden.join("new.tdb"),
            c.join("Assets/tau/common/tau-library.tdb"),
        )
        .unwrap();
        fs::copy(golden.join("after.bin"), c.join(USER)).unwrap();
    });
    let r = &mut run;
    let mut s = answer(r, "Favorites and playlists");
    for step in ["Playlists", "+ New playlist", "Type a name"] {
        s = pick(r, &s, step);
    }
    s = typed(r, &s, "Été | 24");
    s = pick(r, &s, "Search");
    s = typed(r, &s, "beta");
    s = pick(r, &s, "+ Add all 2");
    s = pick(r, &s, "Done");
    assert!(s.contains("Été | 24: 2 tracks"), "{s}");
    let file = r._card.path().join(USER);
    let made = fs::read(&file).unwrap();
    assert_ne!(made, fs::read(golden.join("after.bin")).unwrap());
    for step in ["↩ Back", "↩ Back", "Undo", "2. ", "Yes"] {
        s = pick(r, &s, step);
    }
    assert!(s.contains("3 favorites, 1 playlist"), "{s}");
    s = pick(r, &s, "↩ Back");
    assert!(s.contains("Check the card"), "{s}");
    let log = r.log.lock().unwrap().clone();
    assert!(log.contains("Put back. Saved."), "{log}");
    let mut kept = walk(&r._host.path().join("tau-backups/user-edits"));
    kept.retain(|f| f.contains("tau-user.bin:"));
    assert_eq!(
        kept.len(),
        3,
        "one copy before each of the three writes: {kept:?}"
    );
}

/// `cargo test -p tps-host-test --release -- --ignored --nocapture full_library`: prints times, checks nothing else.
#[test]
#[ignore = "a measurement"]
fn full_library_times() {
    let mut run = load(|c| {
        user_card(c);
        let entries = tau_core::synth(16384, 1600, 700);
        let ix = tau_core::build_index(&entries, &[], "/Assets/tau/common/", &mut Vec::new());
        fs::write(c.join("Assets/tau/common/tau-library.tdb"), ix.unwrap()).unwrap();
        fs::write(c.join(USER), vec![0; 131_072]).unwrap();
    });
    let r = &mut run;
    let time = |what: &str, r: &mut Run, f: &dyn Fn(&mut Run) -> String| {
        let t = std::time::Instant::now();
        let s = f(r);
        println!("{what}: {:?}", t.elapsed());
        s
    };
    let s = time("open", r, &|r| answer(r, "Favorites and playlists"));
    let s = time("favorites", r, &|r| pick(r, &s, "Favorites"));
    let s = time("ask", r, &|r| pick(r, &s, "+ Add tracks"));
    let a = time("albums", r, &|r| pick(r, &s, "Albums"));
    time("an album", r, &|r| pick(r, &a, "1. "));
    let s = pick(r, &s, "Search");
    let s = time("search", r, &|r| typed(r, &s, "mp3"));
    time("one favorite, saved", r, &|r| pick(r, &s, "1. "));
}
