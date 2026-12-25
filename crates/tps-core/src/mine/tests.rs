use super::*;
use std::fs;

const LIBRARY: &[u8] = include_bytes!("../../tests/golden/user_state/new.tdb");
const AFTER: &[u8] = include_bytes!("../../tests/golden/user_state/after.bin");
const USER: &str = "Saves/tau/alfatreze.TAU/tau-user.bin";
const INDEX: &str = "Assets/tau/common/tau-library.tdb";

/// A user at the menus: `pick` takes the first item that starts with the text, as the host would send it.
struct Walk {
    card: tempfile::TempDir,
    host: tempfile::TempDir,
    at: Screen,
}

impl Walk {
    fn new(index: &[u8], user: &[u8]) -> Walk {
        let mut w = Walk {
            card: tempfile::tempdir().unwrap(),
            host: tempfile::tempdir().unwrap(),
            at: done(Vec::new()),
        };
        w.put(INDEX, index);
        w.put(USER, user);
        w.put("Cores/alfatreze.TAU/core.json", b"{}");
        w.open();
        w
    }
    fn put(&self, rel: &str, b: &[u8]) {
        let p = self.card.path().join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, b).unwrap();
    }
    fn user(&self) -> Vec<u8> {
        fs::read(self.card.path().join(USER)).unwrap()
    }
    fn open(&mut self) {
        self.at = open(self.card.path(), self.host.path());
    }
    fn send(&mut self, value: &str) -> &mut Walk {
        let (Ask::Choice { name, .. } | Ask::Text { name, .. }) = &self.at.ask else {
            panic!("no question open: {:?}", self.at)
        };
        assert!(is_mine(name));
        self.at = answer(self.card.path(), self.host.path(), name, value);
        self
    }
    fn items(&self) -> Vec<String> {
        match &self.at.ask {
            Ask::Choice { choices, .. } => choices.clone(),
            other => panic!("not a menu: {other:?}"),
        }
    }
    fn pick(&mut self, start: &str) -> &mut Walk {
        let items = self.items();
        let hit = items.iter().find(|c| c.starts_with(start));
        let hit = hit.unwrap_or_else(|| panic!("no {start:?} in {items:?}"));
        self.send(&hit.clone())
    }
    fn typed(&mut self, text: &str) -> &mut Walk {
        assert!(matches!(self.at.ask, Ask::Text { .. }), "{:?}", self.at);
        self.send(text)
    }
    fn query(&self) -> &str {
        match &self.at.ask {
            Ask::Choice { query, .. } | Ask::Text { query, .. } => query,
            Ask::Main => "",
        }
    }
    fn said(&self) -> String {
        self.at.say.join("\n")
    }
    fn desk(&self) -> Desk {
        Desk::open(self.card.path(), self.host.path(), USER)
            .ok()
            .unwrap()
    }
    fn lists(&self) -> Vec<(String, usize)> {
        let l = self.desk().lists();
        l.into_iter().map(|l| (l.name, l.keys.len())).collect()
    }
}

fn big(tracks: usize) -> Vec<u8> {
    let entries = tau_core::synth(tracks, 40, 9);
    tau_core::build_index(&entries, &[], "/Assets/tau/common/", &mut Vec::new()).unwrap()
}

#[test]
fn a_playlist_from_nothing_to_deleted_and_back() {
    let mut w = Walk::new(LIBRARY, AFTER);
    assert_eq!(w.query(), "TAU: 3 favorites, 1 playlist");
    w.pick(LISTS)
        .pick(NEW)
        .pick(TYPE_NAME)
        .typed(" Road | trip ");
    assert!(
        w.said().contains("Made Road | trip. Saved."),
        "{}",
        w.said()
    );
    w.pick(SEARCH).typed("beta");
    assert!(w.query().contains("in Road | trip"), "{}", w.query());
    w.pick("2. ").pick("1. ").pick(DONE);
    let keys = |w: &Walk| w.desk().lists()[1].keys.clone();
    let (a, b) = (w.desk().key(2).unwrap(), w.desk().key(3).unwrap());
    assert_eq!(keys(&w), [b, a]);
    w.pick("2. ").pick(UP);
    assert_eq!(keys(&w), [a, b]);
    assert!(!w.items().contains(&UP.to_string()), "it is the first now");
    w.pick(BOTTOM).pick(TOP).pick(DOWN).pick(REMOVE);
    assert_eq!(keys(&w), [b]);
    w.pick(OPTIONS).pick(RENAME).typed("日本");
    assert!(w.said().starts_with("! ") && w.lists()[1].0 == "Road | trip");
    w.pick(RENAME).typed("beta").pick(BACK);
    assert_eq!(
        w.lists()[1].0,
        "Road | trip",
        "an old text sent again renames nothing"
    );
    w.pick(RENAME)
        .typed("Été")
        .pick(YES_RENAME)
        .pick(DUPLICATE)
        .pick(BACK);
    assert_eq!(
        w.lists(),
        [("Mine".into(), 3), ("Été".into(), 1), ("Été 2".into(), 1)]
    );
    w.pick("3. ").pick(OPTIONS).pick(UP).pick(UP);
    assert_eq!(w.lists()[0].0, "Été 2");
    let before = w.user();
    w.pick(DELETE).pick(NO);
    assert_eq!(w.user(), before);
    w.pick(DELETE).pick(YES_DELETE);
    assert_eq!(w.lists().len(), 2);
    w.pick(BACK).pick(UNDO).pick("1. ").pick(NO);
    assert_eq!(w.lists().len(), 2);
    w.pick("1. ").pick(YES_RESTORE);
    assert!(w.said().contains("Put back. Saved."), "{}", w.said());
    assert_eq!(w.lists()[0].0, "Été 2");
    assert_eq!(w.query(), "TAU: 3 favorites, 3 playlists");
    w.pick(BACK);
    assert_eq!(w.at.ask, Ask::Main);
}

#[test]
fn favorites_are_searched_toggled_and_made_a_playlist() {
    let mut w = Walk::new(LIBRARY, AFTER);
    w.pick(FAVS).pick("1. ").pick(BACK);
    assert_eq!(w.desk().favorites(), [2, 4, 6]);
    w.pick("1. ").pick(UNFAV);
    assert_eq!(w.desk().favorites(), [4, 6]);
    w.pick(ADD).pick(SEARCH).typed("beta").pick("1. ");
    assert_eq!(w.desk().favorites(), [2, 4, 6]);
    assert!(w.items()[0].starts_with("1. ✓ "), "{:?}", w.items());
    w.pick("1. ✓");
    assert_eq!(w.desk().favorites(), [4, 6]);
    w.pick("+ Add all 2");
    assert_eq!(w.desk().favorites(), [2, 3, 4, 6]);
    assert!(!w.items().iter().any(|i| i.starts_with("+ ")));
    w.pick(DONE).pick(FAV_LIST);
    assert!(w.query().starts_with("Favorites: 4 tracks"));
    w.pick(BACK).pick(BACK).pick(STATS);
    assert!(w.said().contains("Listened"), "{}", w.said());
}

#[test]
fn a_new_playlist_asks_for_music_and_albums_are_ticked() {
    let mut w = Walk::new(LIBRARY, AFTER);
    w.pick(LISTS).pick(NEW).pick(CALL_IT);
    assert!(
        w.query().starts_with("Add tracks to Playlist "),
        "{}",
        w.query()
    );
    assert_eq!(w.items(), [ALBUMS, ARTISTS, FROM_FAVS, SEARCH, DONE]);
    let count = |w: &Walk| w.lists()[1].1;
    w.pick(ALBUMS);
    let albums = w.items();
    // every album can be opened, added, and left again
    let mut total = 0;
    for album in albums.iter().filter(|a| picked(a).is_some()) {
        w.pick(album);
        let n = w.items().iter().filter(|i| picked(i).is_some()).count();
        w.pick("1. ");
        assert!(w.items()[0].starts_with("1. ✓ "));
        assert_eq!(count(&w), total + 1);
        if n > 1 {
            w.pick(&format!("+ Add the other {}", n - 1));
        }
        total += n;
        assert_eq!(count(&w), total);
        assert!(!w.items().iter().any(|i| i.starts_with("+ ")));
        w.pick(BACK);
        assert_eq!(w.items(), albums, "back at the albums");
    }
    assert_eq!(total, w.desk().tracks());
    w.pick(BACK).pick(ARTISTS).pick("1. ").pick("1. ✓");
    assert_eq!(count(&w), total - 1);
    assert!(w.said().contains("Removed"), "{}", w.said());
    w.pick(BACK)
        .pick(BACK)
        .pick(FROM_FAVS)
        .pick(BACK)
        .pick(DONE);
    assert!(w.query().contains("Pick one to move"), "{}", w.query());
}

#[test]
fn empty_lists_do_not_ask_to_pick_one() {
    let mut w = Walk::new(LIBRARY, &vec![0; 131_072]);
    w.pick(LISTS);
    assert!(!w.query().contains("Pick"), "{}", w.query());
    w.pick(NEW).pick(CALL_IT);
    assert_eq!(w.items(), [ALBUMS, ARTISTS, SEARCH, DONE]);
    w.pick(DONE);
    assert_eq!(w.query(), "Playlist 1 is empty");
    w.pick(BACK).pick(BACK).pick(FAVS);
    assert_eq!(w.query(), "No favorites yet");
}

#[test]
fn a_search_without_a_result_can_be_left() {
    let mut w = Walk::new(LIBRARY, AFTER);
    w.pick(FAVS).pick(ADD).pick(SEARCH).typed("nothing|like it");
    assert_eq!(w.items(), [AGAIN, BACK]);
    w.pick(AGAIN).typed("").pick(DONE).pick(BACK);
    w.pick(LISTS).pick("1. ").pick(ADD).pick(SEARCH);
    w.typed("nothing").pick(BACK).pick(DONE);
    assert!(w.query().starts_with("Mine: 3 tracks"));
    assert!(w.items().iter().any(|i| i.ends_with("(file missing)")));
    assert_eq!(w.user(), AFTER, "looking around writes nothing");
}

#[test]
fn long_lists_have_pages_and_only_what_fits_is_added() {
    let mut w = Walk::new(&big(400), &vec![0; 131_072]);
    assert_eq!(w.query(), "TAU: 0 favorites, 0 playlists");
    w.pick(LISTS).pick(NEW).pick("Call it Playlist 1");
    w.pick(SEARCH).typed("mp3");
    assert!(w.query().contains("(page 1 of 67)"), "{}", w.query());
    assert_eq!(w.items().len(), PAGE + 6);
    assert!(!w.items().contains(&PREV.to_string()));
    assert!(w.items().iter().all(|i| i.chars().count() <= WIDTH + 5));
    w.pick(LAST);
    assert!(w.items()[0].starts_with("397. "));
    w.pick(FIRST).pick(NEXT).pick("7. ");
    assert!(w.items()[0].starts_with("7. ✓ "), "the page stays");
    w.pick("+ Add the first 299, more don't fit");
    assert_eq!(w.lists()[0].1, 300);
    w.pick(LAST).pick("400. ");
    assert!(w.said().contains("full"), "{}", w.said());
    w.pick(DONE).pick(LAST);
    assert!(w.items()[0].starts_with("295. "));
    assert!(!w.items().contains(&NEXT.to_string()));
    w.pick(PREV).pick("289. ").pick(REMOVE);
    assert!(w.items()[0].starts_with("289. "));
    w.pick(ADD)
        .pick(SEARCH)
        .typed("mp3")
        .pick(LAST)
        .pick("400. ");
    w.pick(DONE).pick(ADD);
    assert!(w.said().contains("full"), "{}", w.said());
}

#[test]
fn a_menu_that_is_out_of_date_changes_nothing() {
    let mut w = Walk::new(LIBRARY, AFTER);
    w.pick(LISTS).pick("1. ").pick("1. ");
    let old = w.at.clone();
    w.pick(REMOVE);
    let now = w.user();
    w.at = old;
    w.pick(REMOVE);
    assert!(w.said().contains("Nothing was done"));
    assert_eq!(w.user(), now);
    for junk in [
        "mine",
        "mine|x",
        "mine|0",
        "mine|9|1|top",
        "mine|0|5|list|99|99|",
        "mine|0|5|entry|0|99|",
        "mine|0|5|options|99|0|",
        "mine|0|5|hits|99|0|a",
        "mine|0|5|hits|0|0|",
        "mine|0|5|hits|1|0|é",
        "mine|0|5|hits|1|0|a99",
        "mine|0|5|hits|99|0|?a",
        "mine|0|5|add|99|0|",
        "mine|0|5|albums|99|9|",
        "mine|0|5|delete|99|0|",
    ] {
        for value in [
            "",
            "1. x",
            "99. x",
            REMOVE,
            YES_DELETE,
            "+ Add all 2",
            OPTIONS,
            ADD,
            ALBUMS,
            DONE,
            UP,
        ] {
            answer(w.card.path(), w.host.path(), junk, value);
        }
    }
    assert_eq!(w.user(), now);
}

#[test]
fn it_says_what_to_do_first() {
    let w = Walk::new(
        LIBRARY,
        include_bytes!("../../tests/golden/user_state/before.bin"),
    );
    assert_eq!(w.at.ask, Ask::Main);
    assert!(w.said().contains("Run Rebuild first"));
    let mut w = Walk::new(LIBRARY, AFTER);
    w.put(
        "Saves/tau_dev/alfatreze.TAU DEV 1/tau-user.bin",
        &[0; 131_072],
    );
    w.open();
    assert!(
        w.query().starts_with("TAU: "),
        "a removed core is not offered"
    );
    w.put("Cores/alfatreze.TAU DEV 1/core.json", b"{}");
    w.open();
    assert_eq!(w.items(), ["1. TAU", "2. TAU DEV 1", BACK]);
    w.pick("2. ");
    assert_eq!(w.query(), "TAU DEV 1: 0 favorites, 0 playlists");
    fs::remove_dir_all(w.card.path().join("Saves")).unwrap();
    w.open();
    assert!(w.said().contains("Start TAU 0.9") && w.at.ask == Ask::Main);
}

#[test]
fn dates() {
    assert_eq!(date(0), "1970-01-01 00:00 UTC");
    assert_eq!(date(951_827_696), "2000-02-29 12:34 UTC");
    assert_eq!(date(1_798_210_980), "2026-12-25 15:03 UTC");
}
