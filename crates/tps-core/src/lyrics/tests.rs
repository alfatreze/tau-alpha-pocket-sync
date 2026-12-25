use super::*;

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap().map(Result::unwrap) {
        let dest = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy(&e.path(), &dest);
        } else {
            fs::copy(e.path(), dest).unwrap();
        }
    }
}

fn golden() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/lyrics")
}

/// A card with Tau Alpha's example music and, with `new_core`, a TAU that shows lyrics.
fn card(new_core: bool) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    copy(&golden().join("music"), &dir.path().join(MEDIA_ROOT));
    let core = dir.path().join("Cores/alfatreze.TAU");
    fs::create_dir_all(&core).unwrap();
    let slot = if new_core { "tau-user.bin" } else { "x" };
    let data = format!(r#"{{"data":{{"data_slots":[{{"filename":"{slot}"}}]}}}}"#);
    fs::write(core.join("data.json"), data).unwrap();
    dir
}

fn on_card(dir: &tempfile::TempDir) -> Option<Vec<u8>> {
    fs::read(dir.path().join(MEDIA_ROOT).join(LYRICS_FILE)).ok()
}

#[test]
fn the_example_music_gives_the_reference_file_byte_for_byte() {
    let dir = card(true);
    let done = run(dir.path());
    assert_eq!(done.failed, None);
    assert!(on_card(&dir) == Some(fs::read(golden().join("tau-lyrics.bin")).unwrap()));
    // A second run has nothing to do.
    assert_eq!(run(dir.path()), Done::default());
}

#[test]
fn an_older_tau_gets_no_lyrics_file() {
    let dir = card(false);
    assert_eq!(run(dir.path()), Done::default());
    assert_eq!(on_card(&dir), None);
}

#[test]
fn the_plan_says_what_the_run_does_and_writes_nothing() {
    let dir = card(true);
    let tracks = indexed(&dir.path().join(MEDIA_ROOT)).unwrap();
    let p = plan(dir.path(), &tracks);
    assert!(p.to_write && p.unshowable == 1, "{p:?}");
    assert_eq!(on_card(&dir), None);
    assert_eq!(run(dir.path()).written, Some(p.tracks));
    assert!(!plan(dir.path(), &tracks).to_write);
}

#[test]
fn a_file_from_another_tool_stays_when_the_card_has_no_lyrics() {
    let dir = card(true);
    let root = dir.path().join(MEDIA_ROOT);
    let none = ["Files/05 none.mp3".to_string()];
    fs::write(root.join(LYRICS_FILE), b"TLYR from elsewhere").unwrap();
    assert!(!plan(dir.path(), &none).to_write);
}

#[test]
fn two_tracks_with_one_key_get_no_words() {
    let root = golden().join("music");
    let one = "Files/01 lrc.mp3".to_string();
    assert_eq!(find(&root, std::slice::from_ref(&one)).tracks(), 1);
    let both = [one.clone(), one.to_uppercase()];
    assert_eq!(find(&root, &both).tracks(), 0);
}

#[test]
fn damaged_tags_are_no_words_and_no_crash() {
    let dir = tempfile::tempdir().unwrap();
    let good = [
        fs::read(golden().join("music/Tags/1 utf16.mp3")).unwrap(),
        fs::read(golden().join("music/Flac/1 lyrics.flac")).unwrap(),
    ];
    for (whole, name) in good.iter().zip(["a.mp3", "a.flac"]) {
        let path = dir.path().join(name);
        for i in 0..whole.len().min(260) {
            fs::write(&path, &whole[..i]).unwrap();
            text_of(&path);
            let mut bad = whole.clone();
            bad[i] ^= 0xff;
            fs::write(&path, bad).unwrap();
            text_of(&path);
        }
    }
}
