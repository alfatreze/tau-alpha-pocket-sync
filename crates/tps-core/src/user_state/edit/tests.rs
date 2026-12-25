use super::*;

const NEW: &[u8] = include_bytes!("../../../tests/golden/user_state/new.tdb");
const OLD: &[u8] = include_bytes!("../../../tests/golden/user_state/old.tdb");
const BEFORE: &[u8] = include_bytes!("../../../tests/golden/user_state/before.bin");
const AFTER: &[u8] = include_bytes!("../../../tests/golden/user_state/after.bin");
const BACKUP: &[u8] = include_bytes!("../../../tests/golden/user_state/edits/backup.bin");
const EDITED: &[u8] = include_bytes!("../../../tests/golden/user_state/edits/edited.bin");
const STEPS: &str = include_str!("../../../tests/golden/user_state/edits/steps.json");
const USER: &str = "Saves/tau/alfatreze.TAU/tau-user.bin";

struct Card(tempfile::TempDir, tempfile::TempDir);

impl Card {
    fn new(index: &[u8], user: &[u8]) -> Card {
        let c = Card(tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        for (rel, b) in [
            (format!("{MEDIA_ROOT}/{INDEX_NAME}"), index),
            (USER.into(), user),
        ] {
            let p = c.0.path().join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, b).unwrap();
        }
        c
    }
    fn desk(&self) -> Desk {
        self.try_desk().ok().unwrap()
    }
    fn try_desk(&self) -> Result<Desk, String> {
        Desk::open(self.0.path(), self.1.path(), USER)
    }
    fn user(&self) -> Vec<u8> {
        fs::read(self.0.path().join(USER)).unwrap()
    }
}

fn sha(b: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(b)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn every_step_of_the_example_comes_out_byte_for_byte() {
    let doc: serde_json::Value = serde_json::from_str(STEPS).unwrap();
    let c = Card::new(NEW, AFTER);
    let steps = doc["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 13);
    for s in steps {
        let mut d = c.desk();
        let n = |k: &str| s[k].as_u64().unwrap() as usize;
        let name = || s["name"].as_str().unwrap();
        let keys = |d: &Desk| -> Vec<u64> {
            let t = s["tracks"].as_array().into_iter().flatten();
            t.map(|t| d.key(t.as_u64().unwrap() as usize).unwrap())
                .collect()
        };
        match s["op"].as_str().unwrap() {
            "favorite" => d.set_favorite(n("track"), s["on"].as_bool().unwrap()),
            "create" | "import" => {
                let k = keys(&d);
                d.create(name(), k).unwrap();
            }
            "duplicate" => {
                let k = d.lists()[n("list")].keys.clone();
                d.create(name(), k).unwrap();
            }
            "restore" => d.take(BACKUP).unwrap(),
            op => {
                let k = keys(&d);
                d.change(|l| match op {
                    "add" => l[n("list")].keys.extend(k),
                    "remove" => {
                        l[n("list")].keys.remove(n("at"));
                    }
                    "move" => {
                        let x = l[n("list")].keys.remove(n("at"));
                        l[n("list")].keys.insert(n("to"), x);
                    }
                    "rename" => l[n("list")].name = name().into(),
                    "move_list" => {
                        let x = l.remove(n("list"));
                        l.insert(n("to"), x);
                    }
                    "delete" => {
                        l.remove(n("list"));
                    }
                    _ => panic!("{op}"),
                })
                .unwrap();
            }
        }
        assert!(d.save().unwrap());
        assert_eq!(
            sha(&c.user()),
            s["after"]["sha256"].as_str().unwrap(),
            "{s}"
        );
    }
    assert!(c.user() == EDITED);
    let c = Card::new(NEW, &[0; FILE_BYTES]);
    let mut d = c.desk();
    d.set_favorite(1, true);
    assert!(d.save().unwrap());
    assert_eq!(
        sha(&c.user()),
        doc["first_edit_of_a_file_of_zeros"]["sha256"]
            .as_str()
            .unwrap()
    );
}

#[test]
fn an_edit_that_changes_nothing_writes_nothing() {
    for start in [AFTER.to_vec(), vec![0; FILE_BYTES]] {
        let c = Card::new(NEW, &start);
        let mut d = c.desk();
        let had = d.is_favorite(0);
        d.set_favorite(0, !had);
        d.set_favorite(0, had);
        assert!(!d.save().unwrap());
        assert!(c.user() == start && !c.1.path().join(EDITS).exists());
    }
}

#[test]
fn what_must_not_be_edited_is_refused() {
    let mut newer = AFTER.to_vec();
    newer[4] = 9;
    let mut damaged = AFTER.to_vec();
    (damaged[40], damaged[BANK + 40]) = (!damaged[40], !damaged[BANK + 40]);
    for (index, user, why) in [
        (NEW, BEFORE.to_vec(), "Run Rebuild first"),
        // the right library, but records of tracks that are back wait to be folded in: they would undo an edit
        (OLD, BEFORE.to_vec(), "Run Rebuild first"),
        (&b"x"[..], AFTER.to_vec(), "Run Rebuild first"),
        (NEW, newer, "newer TAU"),
        (NEW, damaged, "damaged"),
        (NEW, vec![0; 100], "damaged"),
    ] {
        let c = Card::new(index, &user);
        let e = c
            .try_desk()
            .err()
            .unwrap_or_else(|| panic!("opened: {why}"));
        assert!(e.contains(why), "{e}");
    }
}

#[test]
fn limits_change_nothing() {
    let c = Card::new(NEW, AFTER);
    let mut d = c.desk();
    let lists = d.lists();
    for bad in ["", "  ", "日本", "a\u{7f}", &"x".repeat(32)] {
        assert!(name_of(bad).is_err(), "{bad:?}");
    }
    assert_eq!(name_of(" E\u{301}te\u{301} ").unwrap(), "Été");
    assert!(d.create("Long", vec![1; 301]).is_err());
    assert_eq!(d.lists(), lists);
    // the shared room: what `room` says fits, and not one more
    for n in 0..4 {
        d.create(&format!("L{n}"), vec![1; 300]).unwrap();
    }
    let i = d.create("Rest", Vec::new()).unwrap();
    assert_eq!(d.room(Some(i)), 300);
    d.change(|l| l[i].keys = vec![1; 300]).unwrap();
    d.create("Rest", Vec::new()).unwrap();
    let last = d.lists().len() - 1;
    let fits = d.room(Some(last));
    assert!(fits < 300);
    assert!(d.change(|l| l[last].keys = vec![1; fits + 1]).is_err());
    d.change(|l| l[last].keys = vec![1; fits]).unwrap();
    assert_eq!(d.room(None), 0);
    assert!(d.save().unwrap());

    let c = Card::new(NEW, AFTER);
    let mut d = c.desk();
    for _ in d.lists().len()..MAX_LISTS {
        d.create("x", Vec::new()).unwrap();
    }
    assert!(d.create("x", Vec::new()).is_err() && d.room(None) == 0);
}

#[test]
fn a_write_that_stopped_half_way_leaves_the_state_before_it() {
    let c = Card::new(NEW, AFTER);
    let mut d = c.desk();
    d.set_favorite(0, true);
    let (new, bank) = d.file_now().unwrap().unwrap();
    for cut in [4, 5000, BANK] {
        let mut torn = AFTER.to_vec();
        let at = bank * BANK;
        torn[at..at + cut].copy_from_slice(&new[at..at + cut]);
        torn[at..at + 4].fill(0);
        let c = Card::new(NEW, &torn);
        assert_eq!(c.desk().favorites(), [2, 4, 6]);
    }
}

#[test]
fn every_edit_can_be_undone_and_a_failed_backup_stops_it() {
    let c = Card::new(NEW, AFTER);
    let mut d = c.desk();
    d.set_favorite(0, true);
    d.save().unwrap();
    d.change(|l| l.clear()).unwrap();
    d.save().unwrap();
    let copies = d.copies();
    assert_eq!(
        copies
            .iter()
            .map(|c| (c.favorites, c.playlists))
            .collect::<Vec<_>>(),
        [(4, 1), (3, 1)]
    );
    d.restore(&copies[1].set).unwrap();
    d.save().unwrap();
    let d = c.desk();
    assert_eq!((d.favorites(), d.lists().len()), (vec![2, 4, 6], 1));
    assert_eq!(d.copies().len(), 3);
    assert!(c.desk().restore("../../elsewhere").is_err());

    // an older library: the copy is moved to the one on the card
    let c = Card::new(NEW, AFTER);
    write_checked(
        &c.1.path().join("user-data/000000000001-00").join(USER),
        BEFORE,
    )
    .unwrap();
    let mut d = c.desk();
    let set = d.copies()[0].set.clone();
    assert!(d.restore(&set).unwrap_err().contains("not known"));
    let build = parse(OLD).unwrap().build_id;
    write_checked(&kept_library(c.1.path(), build), OLD).unwrap();
    d.restore(&set).unwrap();
    assert_eq!(d.favorites(), [2, 4, 6]);

    let c = Card::new(NEW, AFTER);
    fs::write(c.1.path().join("libraries"), b"a file in the way").unwrap();
    let mut d = c.desk();
    d.set_favorite(0, true);
    assert!(d.save().unwrap_err().contains("Nothing was changed"));
    assert!(c.user() == AFTER);
}

#[test]
fn old_copies_go_but_one_a_day_stays_for_a_month() {
    let dir = tempfile::tempdir().unwrap();
    let now = 2000 * DAY;
    let mut at = Vec::new();
    for day in 1950..2000 {
        at.extend([day * DAY + 10, day * DAY + 20]);
    }
    for t in &at {
        fs::create_dir(dir.path().join(format!("{t:012}-00"))).unwrap();
    }
    prune_by_day(dir.path(), now);
    let left = sets(dir.path());
    assert_eq!(left.len(), 20 + 20);
    assert!(left[..20].iter().all(|(_, w)| w % DAY == 20));
    assert_eq!(left[0].1 / DAY, 1970);
}

#[test]
fn search_and_export() {
    let c = Card::new(NEW, AFTER);
    let d = c.desk();
    assert_eq!(
        d.find("beta  THREE"),
        [2],
        "accents and capitals don't matter"
    );
    assert!(d.find(" ").is_empty() && d.find("nothing like it").is_empty());
    // "Mine": a file, a missing track, a cue track
    let (name, left) = d.export(c.0.path(), 0).unwrap();
    assert_eq!((name.as_str(), left), ("Mine.m3u", 2));
    let root = c.0.path().join(MEDIA_ROOT);
    assert_eq!(
        fs::read_to_string(root.join("Mine.m3u")).unwrap(),
        "#EXTM3U\n/Alpha/01 One.mp3\n"
    );
    assert_eq!(d.export(c.0.path(), 0).unwrap().0, "Mine 2.m3u");
}
