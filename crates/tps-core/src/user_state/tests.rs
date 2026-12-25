use super::*;

const OLD: &[u8] = include_bytes!("../../tests/golden/user_state/old.tdb");
const NEW: &[u8] = include_bytes!("../../tests/golden/user_state/new.tdb");
const BEFORE: &[u8] = include_bytes!("../../tests/golden/user_state/before.bin");
const AFTER: &[u8] = include_bytes!("../../tests/golden/user_state/after.bin");
const USER: &str = "Saves/tau/alfatreze.TAU/tau-user.bin";

struct Card {
    card: tempfile::TempDir,
    host: tempfile::TempDir,
}

impl Card {
    fn new(index: &[u8], user: &[u8]) -> Card {
        let c = Card {
            card: tempfile::tempdir().unwrap(),
            host: tempfile::tempdir().unwrap(),
        };
        fs::create_dir_all(c.card.path().join(MEDIA_ROOT)).unwrap();
        c.index(index);
        c.user(USER, user);
        fs::create_dir_all(c.card.path().join("Cores/alfatreze.TAU")).unwrap();
        c
    }
    fn index(&self, b: &[u8]) {
        fs::write(self.card.path().join(MEDIA_ROOT).join(INDEX_NAME), b).unwrap();
    }
    fn user(&self, rel: &str, b: &[u8]) {
        let p = self.card.path().join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, b).unwrap();
    }
    fn read(&self, rel: &str) -> Vec<u8> {
        fs::read(self.card.path().join(rel)).unwrap()
    }
    fn state(&self) -> State {
        inspect(self.card.path(), self.host.path())[0].state.clone()
    }
    fn back_up(&self) {
        back_up(self.card.path(), self.host.path()).unwrap();
    }
    fn sync(&self) -> Vec<Synced> {
        sync(self.card.path(), self.host.path())
    }
}

#[test]
fn the_example_file_comes_out_byte_for_byte() {
    assert!(rebase_file(BEFORE, OLD, NEW).as_deref() == Some(AFTER));
    assert_eq!(rebase_file(AFTER, OLD, NEW), None, "nothing to do twice");
}

#[test]
fn the_file_follows_the_library_and_the_old_one_is_kept_off_the_card() {
    let c = Card::new(OLD, BEFORE);
    c.user("Saves/tau_dev/alfatreze.TAU DEV 1/tau-user.bin", BEFORE);
    // a core that was removed: moved as well, without a word
    let gone = "Saves/tau_dev/alfatreze.TAU DEV 2/tau-user.bin";
    c.user(gone, BEFORE);
    fs::create_dir_all(c.card.path().join("Cores/alfatreze.TAU DEV 1")).unwrap();
    c.back_up();
    c.index(NEW);
    assert_eq!(c.state(), State::Waiting);
    let done = c.sync();
    assert!(
        done.len() == 2 && done.iter().all(|s| s.result.is_ok()),
        "{done:?}"
    );
    assert!(c.read(USER) == AFTER);
    assert!(c.read("Saves/tau_dev/alfatreze.TAU DEV 1/tau-user.bin") == AFTER);
    assert!(c.read(gone) == AFTER);
    assert_eq!(c.state(), State::Current);
    assert!(c.sync().is_empty());
    let set = fs::read_dir(c.host.path().join("user-data"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap();
    assert!(fs::read(set.path().join(USER)).unwrap() == BEFORE);
}

#[test]
fn a_rebuild_that_stopped_before_the_move_is_finished_by_the_next_one() {
    let c = Card::new(OLD, BEFORE);
    c.back_up();
    c.index(NEW);
    c.back_up(); // the next run backs up again: the library on the card is not the file's any more
    assert!(c.sync()[0].result.is_ok());
    assert!(c.read(USER) == AFTER);
}

#[test]
fn a_move_that_stopped_half_way_leaves_the_old_favorites_and_can_be_repeated() {
    let Parsed::Ok(g) = read(BEFORE) else {
        panic!()
    };
    let at = (1 - g.bank) * BANK;
    for written in [0, 4, 5, 31, 32, 1000, BANK - 1] {
        let mut half = BEFORE.to_vec();
        half[at..at + 4].fill(0);
        if written > 4 {
            half[at + 4..at + written].copy_from_slice(&AFTER[at + 4..at + written]);
        }
        let c = Card::new(OLD, &half);
        c.back_up();
        c.index(NEW);
        assert!(c.sync()[0].result.is_ok(), "{written}");
        assert!(c.read(USER) == AFTER, "{written}");
    }
}

#[test]
fn without_the_old_library_the_file_is_left_alone_and_check_says_so() {
    let c = Card::new(NEW, BEFORE);
    assert_eq!(c.state(), State::Unmatched);
    assert!(c.sync()[0].result.is_err());
    assert!(c.read(USER) == BEFORE);
}

#[test]
fn files_that_must_not_be_written_are_not() {
    let mut newer = BEFORE.to_vec();
    newer[BANK..BANK + 6].copy_from_slice(b"TUSR\x02\0");
    let mut damaged = BEFORE.to_vec();
    damaged[40] ^= 1;
    damaged[BANK + 40] ^= 1;
    for (user, state) in [
        (newer, State::Newer),
        (damaged, State::Damaged),
        (vec![0; FILE_BYTES], State::Empty),
        (
            BEFORE[1..].to_vec(),
            State::WrongSize(FILE_BYTES as u64 - 1),
        ),
    ] {
        let c = Card::new(OLD, &user);
        c.back_up();
        c.index(NEW);
        assert_eq!(c.state(), state);
        assert!(c.sync().is_empty() && c.read(USER) == user, "{state:?}");
    }
}

#[test]
fn a_backup_that_cannot_be_made_stops_the_rebuild() {
    let c = Card::new(OLD, BEFORE);
    let not_a_folder = c.host.path().join("file");
    fs::write(&not_a_folder, b"x").unwrap();
    assert!(back_up(c.card.path(), &not_a_folder).is_err());
}

#[test]
fn a_whole_rebuild_with_no_music_left_to_list_changes_nothing() {
    let c = Card::new(NEW, AFTER);
    let r = crate::library::run(c.card.path(), &mut |_, _| {}, false, c.host.path());
    assert!(r.is_err());
    assert!(c.read(USER) == AFTER);
}

#[test]
fn the_backup_folder_keeps_the_newest_twenty() {
    let c = Card::new(OLD, BEFORE);
    for _ in 0..KEEP_BACKUPS + 3 {
        c.back_up();
    }
    let sets = fs::read_dir(c.host.path().join("user-data"))
        .unwrap()
        .count();
    assert_eq!(sets, KEEP_BACKUPS);
}

#[test]
fn check_speaks_about_the_file_only_when_it_matters() {
    let text = |state: State| {
        crate::report::render(&crate::Report {
            cores: vec![("TAU".into(), "0.9.0".into())],
            media_root_found: true,
            index_bytes: Some(1),
            user_files: vec![UserFile {
                core: "TAU".into(),
                rel: USER.into(),
                installed: true,
                state,
                favorites: 3,
                played: 1,
                playlists: 2,
            }],
            ..crate::Report::default()
        })
    };
    assert!(text(State::Current).contains("Kept in TAU: 3 favorites, 1 track played, 2 playlists"));
    assert!(text(State::Current).contains("ALL GOOD") && text(State::Empty).contains("ALL GOOD"));
    let waiting = text(State::Waiting);
    assert!(
        waiting.contains("favorites wait for a sync") && waiting.contains("-> Rebuild the library")
    );
    let size = text(State::WrongSize(5));
    assert!(
        size.contains("5 bytes, not 131072") && size.contains(&format!("-> delete {USER}")),
        "{size}"
    );
    assert!(!text(State::Unmatched).contains("ALL GOOD"));
}
