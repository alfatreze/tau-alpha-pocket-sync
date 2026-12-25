//! The "Favorites and playlists" menus: TAU's own favorites, statistics and playlists of one core, seen and edited.
//!
//! The host shows one question at a time and sends back its name and the answer. Everything a menu needs to understand
//! its answer is in that name (which core, which state of the file, which view), so nothing has to be remembered
//! between calls, and an answer to a menu that is out of date changes nothing.
//!
//! Every pick that changes something is saved at once, after a copy to the computer; "Undo" puts a copy back.

use std::path::Path;

use crate::report::{header, plural};
use crate::user_state::edit::{Desk, List, name_of};
use crate::user_state::{find, installed};

/// What to show next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    Choice {
        name: String,
        query: String,
        choices: Vec<String>,
    },
    Text {
        name: String,
        query: String,
    },
    /// Back to the plugin's main menu.
    Main,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Screen {
    /// Printed above the question.
    pub say: Vec<String>,
    pub ask: Ask,
}

/// How many items one page lists. Pocket Sync's window is always 600 x 900, every item is a button of its own row, and
/// a plugin can't change either.
const PAGE: usize = 6;
/// Letters of an item that fit on one row.
const WIDTH: usize = 44;
const PREFIX: &str = "mine";
const BACK: &str = "↩ Back";
const NEXT: &str = "Next page";
const PREV: &str = "Previous page";
const FIRST: &str = "First page";
const LAST: &str = "Last page";
const LISTS: &str = "Playlists";
const FAVS: &str = "Favorites";
const STATS: &str = "Play counts";
const UNDO: &str = "Undo, or go back to an earlier state";
const NEW: &str = "+ New playlist";
const COPY: &str = "+ Copy a playlist of the library";
const ADD: &str = "+ Add tracks";
const OPTIONS: &str = "Rename, delete, more";
const DONE: &str = "Done";
const ALBUMS: &str = "Albums";
const ARTISTS: &str = "Artists";
const FROM_FAVS: &str = "Your favorites";
const SEARCH: &str = "Search";
const FAV_LIST: &str = "Make a playlist of them";
const RENAME: &str = "Rename";
const DUPLICATE: &str = "Make a copy";
const UP: &str = "Move up";
const DOWN: &str = "Move down";
const TOP: &str = "Move to the top";
const BOTTOM: &str = "Move to the bottom";
const EXPORT: &str = "Save as an .m3u file on the card";
const DELETE: &str = "Delete";
const REMOVE: &str = "Remove from the playlist";
const UNFAV: &str = "Remove from favorites";
const AGAIN: &str = "Search again";
const TYPE_NAME: &str = "Type a name";
const YES_RENAME: &str = "Yes, rename it";
const YES_DELETE: &str = "Yes, delete it";
const YES_RESTORE: &str = "Yes, go back to it";
const NO: &str = "No";

/// The files of the cores on the card. A removed core's file stays under `Saves/`, but there is nothing to edit it for.
fn files(card: &Path) -> Vec<(String, String)> {
    let mut all = find(card);
    all.retain(|(_, rel)| installed(card, rel));
    all
}

/// Is this the name of one of these menus?
pub fn is_mine(name: &str) -> bool {
    name.split('|').next() == Some(PREFIX)
}

/// The first menu: the core to look at, or its overview when there is only one.
pub fn open(card: &Path, backups: &Path) -> Screen {
    let files = files(card);
    match files.as_slice() {
        [] => done(vec![
            "TAU has not saved favorites on this card yet.".into(),
            "Start TAU 0.9 or later on the Pocket once, quit it, and come back.".into(),
        ]),
        [_] => Menu::enter(card, backups, 0, Vec::new()),
        _ => Screen {
            say: Vec::new(),
            ask: Ask::Choice {
                name: format!("{PREFIX}|cores"),
                query: "Which TAU?".into(),
                choices: numbered(files.iter().map(|(core, _)| core.clone()), 0)
                    .chain([BACK.to_string()])
                    .collect(),
            },
        },
    }
}

/// The answer `value` to the menu `name`.
pub fn answer(card: &Path, backups: &Path, name: &str, value: &str) -> Screen {
    let mut f = name.splitn(7, '|').skip(1);
    let core = f.next().unwrap_or_default();
    if core == "cores" {
        return match picked(value) {
            Some(i) => Menu::enter(card, backups, i, Vec::new()),
            None => done(Vec::new()),
        };
    }
    let core: usize = core.parse().unwrap_or(usize::MAX);
    let version = f.next().unwrap_or_default().to_string();
    let view = f.next().unwrap_or_default().to_string();
    let mut num = || f.next().and_then(|n| n.parse().ok()).unwrap_or(0);
    let (a, b) = (num(), num());
    let rest = f.next().unwrap_or_default().to_string();
    let mut m = match Menu::open(card, backups, core) {
        Ok(m) => m,
        Err(why) => return done(vec![why]),
    };
    if m.desk.version().to_string() != version {
        m.say
            .push("The file has changed since that menu. Nothing was done.".into());
        return m.top();
    }
    m.answer(&view, a, b, &rest, value.trim())
}

fn done(say: Vec<String>) -> Screen {
    Screen {
        say,
        ask: Ask::Main,
    }
}

/// "1. Mine": the number is what an answer is read by, so two equal titles are no problem.
fn numbered(items: impl Iterator<Item = String>, first: usize) -> impl Iterator<Item = String> {
    items
        .enumerate()
        .map(move |(i, s)| format!("{}. {}", first + i + 1, short(&s)))
}

/// Cut to one row; the number says which one it is.
fn short(s: &str) -> String {
    if s.chars().count() <= WIDTH {
        return s.into();
    }
    let cut: String = s.chars().take(WIDTH - 1).collect();
    format!("{}…", cut.trim_end())
}

fn picked(value: &str) -> Option<usize> {
    let (n, _) = value.split_once(". ")?;
    n.parse::<usize>().ok()?.checked_sub(1)
}

/// "2026-12-25 14:03 UTC"
fn date(secs: u64) -> String {
    let (days, s) = ((secs / 86400) as i64, secs % 86400);
    // days since 1970 to a date (Howard Hinnant's `civil_from_days`)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, (mp + 2) % 12 + 1);
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year}-{month:02}-{day:02} {:02}:{:02} UTC",
        s / 3600,
        s / 60 % 60
    )
}

fn tracks(n: usize) -> String {
    plural(n as u64, "track", "tracks")
}

struct Menu<'a> {
    card: &'a Path,
    core: usize,
    label: String,
    desk: Desk,
    say: Vec<String>,
}

impl<'a> Menu<'a> {
    fn open(card: &'a Path, backups: &Path, core: usize) -> Result<Self, String> {
        let files = files(card);
        let (label, rel) = files.get(core).ok_or("That file is gone.")?;
        Ok(Menu {
            card,
            core,
            label: label.clone(),
            desk: Desk::open(card, backups, rel).map_err(|e| format!("{label}: {e}"))?,
            say: Vec::new(),
        })
    }

    fn enter(card: &'a Path, backups: &Path, core: usize, say: Vec<String>) -> Screen {
        match Self::open(card, backups, core) {
            Ok(m) => Menu { say, ..m }.top(),
            Err(why) => done(vec![why]),
        }
    }

    // ---- building a question ----

    fn name(&self, view: &str, a: usize, b: usize, rest: &str) -> String {
        let (core, version) = (self.core, self.desk.version());
        format!("{PREFIX}|{core}|{version}|{view}|{a}|{b}|{rest}")
    }

    fn choice(
        self,
        (view, a, b, rest): (&str, usize, usize, &str),
        query: String,
        mut choices: Vec<String>,
    ) -> Screen {
        choices.push(BACK.into());
        Screen {
            ask: Ask::Choice {
                name: self.name(view, a, b, rest),
                query,
                choices,
            },
            say: self.say,
        }
    }

    /// A question without a Back item.
    fn ask(self, at: (&str, usize, usize, &str), query: String, items: Vec<&str>) -> Screen {
        let choices = items.into_iter().map(String::from).collect();
        Screen {
            ask: Ask::Choice {
                name: self.name(at.0, at.1, at.2, at.3),
                query,
                choices,
            },
            say: self.say,
        }
    }

    fn text(self, view: &str, a: usize, query: String) -> Screen {
        Screen {
            ask: Ask::Text {
                name: self.name(view, a, 0, ""),
                query,
            },
            say: self.say,
        }
    }

    /// One page of `all`, numbered through, and the page items it needs. Returns the page that is really shown.
    fn page(all: &[String], page: usize) -> (Vec<String>, usize) {
        let page = page.min(all.len().saturating_sub(1) / PAGE);
        let first = page * PAGE;
        let mut v: Vec<String> =
            numbered(all.iter().skip(first).take(PAGE).cloned(), first).collect();
        if all.len() > first + PAGE {
            v.push(NEXT.into());
        }
        if page > 0 {
            v.push(PREV.into());
        }
        // only where there is something to jump over
        if page > 1 {
            v.push(FIRST.into());
        }
        if all.len() > first + 2 * PAGE {
            v.push(LAST.into());
        }
        (v, page)
    }

    /// ", page 2 of 5" for a question, nothing when there is one page.
    fn of(n: usize, page: usize) -> String {
        if n <= PAGE {
            return String::new();
        }
        format!(" (page {} of {})", page + 1, n.div_ceil(PAGE))
    }

    fn turn(value: &str, page: usize) -> Option<usize> {
        match value {
            FIRST => Some(0),
            LAST => Some(usize::MAX),
            NEXT => Some(page + 1),
            PREV => Some(page.saturating_sub(1)),
            _ => None,
        }
    }

    fn save(&mut self, what: String) {
        match self.desk.save() {
            Ok(true) => self.say.push(format!("{what} Saved.")),
            Ok(false) => self.say.push("Nothing to change.".into()),
            Err(why) => self.say.push(format!("! {why}")),
        }
    }

    /// Changes the playlists and saves.
    fn edit(&mut self, what: String, f: impl FnOnce(&mut Vec<List>)) {
        match self.desk.change(f) {
            Ok(()) => self.save(what),
            Err(why) => self.say.push(format!("! {why}")),
        }
    }

    // ---- the views ----

    fn top(self) -> Screen {
        let query = format!(
            "{}: {}, {}",
            self.label,
            plural(self.desk.favorites().len() as u64, "favorite", "favorites"),
            plural(self.desk.lists().len() as u64, "playlist", "playlists")
        );
        let items = [LISTS, FAVS, STATS, UNDO].map(String::from).to_vec();
        self.choice(("top", 0, 0, ""), query, items)
    }

    fn lists(self) -> Screen {
        self.lists_at(0)
    }

    fn lists_at(self, page: usize) -> Screen {
        let all: Vec<String> = self
            .desk
            .lists()
            .iter()
            .map(|l| with_count(&l.name, &tracks(l.keys.len())))
            .collect();
        let (mut items, page) = Self::page(&all, page);
        items.push(NEW.into());
        if !self.desk.library_lists().is_empty() {
            items.push(COPY.into());
        }
        let query = if all.is_empty() {
            "No playlists yet. Make one:".into()
        } else {
            format!(
                "Your playlists{}. Pick one to open it",
                Self::of(all.len(), page)
            )
        };
        self.choice(("lists", 0, page, ""), query, items)
    }

    fn list(self, i: usize, page: usize) -> Screen {
        let lists = self.desk.lists();
        let Some(l) = lists.get(i) else {
            return self.lists();
        };
        let all: Vec<String> = l
            .keys
            .iter()
            .map(|&k| {
                self.desk
                    .track(k)
                    .map_or_else(|| "(file missing)".into(), |t| self.desk.label(t))
            })
            .collect();
        let (mut items, page) = Self::page(&all, page);
        items.extend([ADD.into(), OPTIONS.into()]);
        let query = if all.is_empty() {
            format!("{} is empty", l.name)
        } else {
            format!(
                "{}: {}{}. Pick one to move or remove it",
                l.name,
                tracks(all.len()),
                Self::of(all.len(), page)
            )
        };
        self.choice(("list", i, page, ""), query, items)
    }

    fn options(self, i: usize) -> Screen {
        let lists = self.desk.lists();
        let Some(l) = lists.get(i) else {
            return self.lists();
        };
        let mut items = vec![RENAME, DUPLICATE];
        if i > 0 {
            items.push(UP);
        }
        if i + 1 < lists.len() {
            items.push(DOWN);
        }
        items.extend([EXPORT, DELETE]);
        let items = items.into_iter().map(String::from).collect();
        self.choice(("options", i, 0, ""), l.name.clone(), items)
    }

    fn entry(self, i: usize, at: usize) -> Screen {
        let lists = self.desk.lists();
        let Some((l, &key)) = lists.get(i).and_then(|l| Some((l, l.keys.get(at)?))) else {
            return self.list(i, 0);
        };
        let mut items = vec![REMOVE];
        if at > 0 {
            items.extend([UP, TOP]);
        }
        if at + 1 < l.keys.len() {
            items.extend([DOWN, BOTTOM]);
        }
        let items = items.into_iter().map(String::from).collect();
        let what = self
            .desk
            .track(key)
            .map_or_else(|| "(file missing)".into(), |t| self.desk.label(t));
        let query = format!("{}. {what}", at + 1);
        self.choice(("entry", i, at, ""), query, items)
    }

    fn favorites(self, page: usize) -> Screen {
        let favs = self.desk.favorites();
        let all: Vec<String> = favs.iter().map(|&t| self.desk.label(t)).collect();
        let (mut items, page) = Self::page(&all, page);
        items.push(ADD.into());
        let fits = self.desk.room(None).min(favs.len());
        if fits > 0 {
            items.push(if fits < favs.len() {
                format!("{FAV_LIST} (only {fits} fit)")
            } else {
                FAV_LIST.into()
            });
        }
        let query = if favs.is_empty() {
            "No favorites yet".into()
        } else {
            format!(
                "{}{}. Pick one to remove it",
                plural(favs.len() as u64, "favorite", "favorites"),
                Self::of(favs.len(), page)
            )
        };
        self.choice(("favs", 0, page, ""), query, items)
    }

    /// Where to add tracks from. `target`, here and below: 0 = favorites, else playlist `target - 1`.
    fn sources(self, target: usize) -> Screen {
        let mut items = vec![ALBUMS, ARTISTS];
        if target > 0 && !self.desk.favorites().is_empty() {
            items.push(FROM_FAVS);
        }
        items.extend([SEARCH, DONE]);
        let query = format!("Add tracks to {} from:", self.target(target));
        self.ask(("add", target, 0, ""), query, items)
    }

    fn target(&self, target: usize) -> String {
        match target {
            0 => "your favorites".into(),
            t => {
                let lists = self.desk.lists();
                lists
                    .get(t - 1)
                    .map_or_else(String::new, |l| l.name.clone())
            }
        }
    }

    fn groups(self, target: usize, artists: bool, page: usize) -> Screen {
        let all: Vec<String> = self
            .desk
            .groups(artists)
            .iter()
            .map(|(_, name, t)| with_count(name, &t.len().to_string()))
            .collect();
        let (mut items, page) = Self::page(&all, page);
        items.push(DONE.into());
        let (view, what) = if artists {
            ("artists", plural(all.len() as u64, "artist", "artists"))
        } else {
            ("albums", plural(all.len() as u64, "album", "albums"))
        };
        let query = format!(
            "{what}{}. Pick one to see its tracks",
            Self::of(all.len(), page)
        );
        self.choice((view, target, page, ""), query, items)
    }

    /// The tracks a source stands for, and what to call it: `f` the favorites, `a3` an album, `r3` an artist, `?words` a search.
    fn source(&self, from: &str) -> (Vec<usize>, String) {
        let rest = from.get(1..).unwrap_or_default();
        match from.chars().next() {
            Some('?') => (self.desk.find(rest), format!("\"{rest}\"")),
            Some('f') => (self.desk.favorites(), "Your favorites".into()),
            Some(kind @ ('a' | 'r')) => self
                .desk
                .groups(kind == 'r')
                .into_iter()
                .find(|g| g.0.to_string() == rest)
                .map(|g| (g.2, g.1))
                .unwrap_or_default(),
            _ => Default::default(),
        }
    }

    /// Which of `found` are in the target already.
    fn chosen(&self, target: usize, found: &[usize]) -> Vec<bool> {
        if target == 0 {
            return found.iter().map(|&t| self.desk.is_favorite(t)).collect();
        }
        let lists = self.desk.lists();
        let keys = lists.get(target - 1).map_or(&[][..], |l| &l.keys[..]);
        let has = |t: usize| self.desk.key(t).is_some_and(|k| keys.contains(&k));
        found.iter().map(|&t| has(t)).collect()
    }

    /// Tracks to pick from, those in the target ticked; picking one switches it on or off.
    fn hits(self, target: usize, page: usize, from: &str) -> Screen {
        let (found, what) = self.source(from);
        let search = from.starts_with('?');
        if found.is_empty() {
            let query = format!("Nothing found for {what}");
            let items = if search {
                vec![AGAIN.into()]
            } else {
                Vec::new()
            };
            return self.choice(("hits", target, 0, from), query, items);
        }
        let on = self.chosen(target, &found);
        let all: Vec<String> = found
            .iter()
            .zip(&on)
            .map(|(&t, &on)| {
                let label = match from.starts_with('a') {
                    true => self.desk.words(t).0,
                    false => self.desk.label(t),
                };
                format!("{}{label}", if on { TICK } else { "" })
            })
            .collect();
        let (mut items, page) = Self::page(&all, page);
        items.extend(self.add_all(target, &found, &on));
        if search {
            items.push(AGAIN.into());
        }
        items.push(DONE.into());
        let query = format!(
            "{}{}. Pick tracks to add them; ✓ = in {}, pick again to remove",
            short(&what),
            Self::of(all.len(), page),
            self.target(target)
        );
        self.choice(("hits", target, page, from), query, items)
    }

    /// "Add all 12", only when it would do something; it says so when fewer fit.
    fn add_all(&self, target: usize, found: &[usize], on: &[bool]) -> Option<String> {
        let new = on.iter().filter(|&&on| !on).count();
        let fits = match target {
            0 => new,
            t => self.desk.room(Some(t - 1)).min(new),
        };
        match fits {
            _ if found.len() < 2 || fits == 0 => None,
            _ if fits < new => Some(format!("+ Add the first {fits}, more don't fit")),
            _ if new < found.len() => Some(format!("+ Add the other {new}")),
            _ => Some(format!("+ Add all {new}")),
        }
    }

    /// Done adding.
    fn added(self, target: usize) -> Screen {
        match target {
            0 => self.favorites(0),
            t => self.list(t - 1, 0),
        }
    }

    fn stats(mut self) -> Screen {
        let secs = self.desk.listened();
        let played = self.desk.played();
        self.say.push(header("PLAY COUNTS"));
        self.say.push(format!(
            "  Listened: {} h {} min",
            secs / 3600,
            secs / 60 % 60
        ));
        self.say.push(format!("  Played: {}", tracks(played.len())));
        for (t, n) in played.iter().take(20) {
            // the count stops at 255 in the file
            let more = if *n == u8::MAX { "+" } else { "" };
            let line = format!("  {n}{more} x {}", self.desk.label(*t));
            self.say.push(line);
        }
        self.top()
    }

    fn copies(mut self, page: usize) -> Screen {
        let copies = self.desk.copies();
        if copies.is_empty() {
            self.say
                .push("There is no backup yet: one is made before every change.".into());
            return self.top();
        }
        let all: Vec<String> = copies
            .iter()
            .map(|c| {
                format!(
                    "{}: {}, {}",
                    date(c.when),
                    plural(c.favorites as u64, "favorite", "favorites"),
                    plural(c.playlists as u64, "playlist", "playlists")
                )
            })
            .collect();
        let (items, page) = Self::page(&all, page);
        let query = format!(
            "The first one is how it was before the last change{}",
            Self::of(all.len(), page)
        );
        self.choice(("copies", 0, page, ""), query, items)
    }

    // ---- the answers ----

    fn answer(mut self, view: &str, a: usize, b: usize, rest: &str, value: &str) -> Screen {
        let pick = picked(value);
        match view {
            "top" => match value {
                LISTS => self.lists(),
                FAVS => self.favorites(0),
                STATS => self.stats(),
                UNDO => self.copies(0),
                _ => done(self.say),
            },
            "lists" => match (value, pick) {
                (NEW, _) => {
                    let named = format!("{CALL_IT}{}", self.desk.default_name());
                    let query = "A new playlist".into();
                    self.choice(("name", 0, 0, ""), query, vec![named, TYPE_NAME.into()])
                }
                (COPY, _) => self.library_page(0),
                (_, Some(i)) => self.list(i, 0),
                _ => match Self::turn(value, b) {
                    Some(page) => self.lists_at(page),
                    None => self.top(),
                },
            },
            "name" => match value {
                TYPE_NAME => self.text("new", 0, "Name of the new playlist".into()),
                _ if value.starts_with(CALL_IT) => {
                    let name = self.desk.default_name();
                    match self.desk.create(&name, Vec::new()) {
                        Ok(i) => {
                            self.save(format!("Made {name}."));
                            self.sources(i + 1)
                        }
                        Err(why) => {
                            self.say.push(format!("! {why}"));
                            self.lists()
                        }
                    }
                }
                _ => self.lists(),
            },
            "new" => {
                if value.is_empty() {
                    return self.lists();
                }
                match name_of(value).and_then(|n| Ok((self.desk.create(&n, Vec::new())?, n))) {
                    Ok((i, n)) => {
                        self.save(format!("Made {n}."));
                        self.sources(i + 1)
                    }
                    Err(why) => {
                        self.say.push(format!("! {why}"));
                        self.lists()
                    }
                }
            }
            "copy" => match pick {
                Some(i) => self.copy(i),
                None => match Self::turn(value, b) {
                    Some(page) => self.library_page(page),
                    None => self.lists(),
                },
            },
            "list" => match (value, pick) {
                (ADD, _) => {
                    if self.desk.room(Some(a)) == 0 {
                        self.say.push(FULL.into());
                        return self.list(a, b);
                    }
                    self.sources(a + 1)
                }
                (OPTIONS, _) => self.options(a),
                (_, Some(at)) => self.entry(a, at),
                _ => match Self::turn(value, b) {
                    Some(page) => self.list(a, page),
                    None => self.lists(),
                },
            },
            "entry" => self.entry_answer(a, b, value),
            "options" => self.options_answer(a, value),
            "rename" => {
                if value.is_empty() {
                    return self.options(a);
                }
                match name_of(value) {
                    // asked again, because Pocket Sync sends the text typed before when the field is left empty
                    Ok(n) => {
                        let query = format!("Rename it to {n}?");
                        let items = vec![YES_RENAME.into()];
                        self.choice(("renamed", a, 0, &n), query, items)
                    }
                    Err(why) => {
                        self.say.push(format!("! {why}"));
                        self.options(a)
                    }
                }
            }
            "renamed" => {
                if value == YES_RENAME {
                    self.edit(format!("Now called {rest}."), |l| {
                        if let Some(l) = l.get_mut(a) {
                            l.name = rest.into();
                        }
                    });
                }
                self.options(a)
            }
            "delete" => {
                if value != YES_DELETE {
                    return self.options(a);
                }
                self.edit("Deleted.".into(), |l| {
                    if a < l.len() {
                        l.remove(a);
                    }
                });
                self.lists()
            }
            "favs" => match (value, pick) {
                (ADD, _) => self.sources(0),
                (_, Some(i)) => match self.desk.favorites().get(i) {
                    Some(&t) => {
                        let query = self.desk.label(t);
                        self.choice(("fav", t, b, ""), query, vec![UNFAV.into()])
                    }
                    None => self.favorites(b),
                },
                _ if value.starts_with(FAV_LIST) => {
                    let mut keys = self.keys(&self.desk.favorites());
                    keys.truncate(self.desk.room(None));
                    self.create("Favorites", keys)
                }
                _ => match Self::turn(value, b) {
                    Some(page) => self.favorites(page),
                    None => self.top(),
                },
            },
            "fav" => {
                if value == UNFAV {
                    self.desk.set_favorite(a, false);
                    self.save("Not a favorite any more.".into());
                }
                self.favorites(b)
            }
            "add" => match value {
                ALBUMS => self.groups(a, false, 0),
                ARTISTS => self.groups(a, true, 0),
                FROM_FAVS => self.hits(a, 0, "f"),
                SEARCH => self.text("find", a, FIND.into()),
                _ => self.added(a),
            },
            "albums" | "artists" => {
                let artists = view == "artists";
                if let Some(page) = Self::turn(value, b) {
                    return self.groups(a, artists, page);
                }
                let hit = pick.and_then(|i| self.desk.groups(artists).get(i).map(|g| g.0));
                match hit {
                    Some(id) => {
                        let from = format!("{}{id}", if artists { 'r' } else { 'a' });
                        self.hits(a, 0, &from)
                    }
                    None if value == DONE => self.added(a),
                    None => self.sources(a),
                }
            }
            "find" if value.is_empty() => self.sources(a),
            "find" => self.hits(a, 0, &format!("?{value}")),
            "hits" => self.hits_answer(a, b, rest, value),
            "copies" => match pick.and_then(|i| self.desk.copies().get(i).cloned()) {
                Some(c) => {
                    let query = format!(
                        "Put favorites, play counts and playlists back to {}? (This can be undone too)",
                        date(c.when)
                    );
                    Screen {
                        ask: Ask::Choice {
                            name: self.name("restore", 0, b, &c.set),
                            query,
                            choices: vec![YES_RESTORE.into(), NO.into()],
                        },
                        say: self.say,
                    }
                }
                None => match Self::turn(value, b) {
                    Some(page) => self.copies(page),
                    None => self.top(),
                },
            },
            "restore" => {
                if value != YES_RESTORE {
                    return self.copies(b);
                }
                match self.desk.restore(rest) {
                    Ok(()) => self.save("Put back.".into()),
                    Err(why) => self.say.push(format!("! {why}")),
                }
                self.top()
            }
            _ => self.top(),
        }
    }

    fn keys(&self, tracks: &[usize]) -> Vec<u64> {
        tracks.iter().filter_map(|&t| self.desk.key(t)).collect()
    }

    fn library_page(self, page: usize) -> Screen {
        let room = self.desk.room(None);
        let all: Vec<String> = self
            .desk
            .library_lists()
            .into_iter()
            .map(|(name, t)| {
                let mut n = tracks(t.len());
                if t.len() > room {
                    n.push_str(&format!(", only {room} fit"));
                }
                with_count(&name, &n)
            })
            .collect();
        let (items, page) = Self::page(&all, page);
        let query = format!(
            "Playlists of the library (from .m3u files){}",
            Self::of(all.len(), page)
        );
        self.choice(("copy", 0, page, ""), query, items)
    }

    /// A new playlist called `name` (or `name 2`, ...), opened.
    fn create(mut self, name: &str, keys: Vec<u64>) -> Screen {
        let name = self.desk.free_name(name);
        let n = keys.len();
        match self.desk.create(&name, keys) {
            Ok(i) => {
                self.save(format!("Made {name} with {}.", tracks(n)));
                self.list(i, 0)
            }
            Err(why) => {
                self.say.push(format!("! {why}"));
                self.lists()
            }
        }
    }

    fn copy(self, i: usize) -> Screen {
        let lists = self.desk.library_lists();
        let Some((name, t)) = lists.get(i) else {
            return self.lists();
        };
        let mut keys = self.keys(t);
        keys.truncate(self.desk.room(None));
        self.create(name, keys)
    }

    fn entry_answer(mut self, i: usize, at: usize, value: &str) -> Screen {
        let lists = self.desk.lists();
        let Some(n) = lists.get(i).map(|l| l.keys.len()).filter(|&n| at < n) else {
            return self.list(i, 0);
        };
        if value == REMOVE {
            self.edit("Removed.".into(), |l| {
                l[i].keys.remove(at);
            });
            return self.list(i, at / PAGE);
        }
        let to = match value {
            UP => at.saturating_sub(1),
            DOWN => (at + 1).min(n - 1),
            TOP => 0,
            BOTTOM => n - 1,
            _ => return self.list(i, at / PAGE),
        };
        self.edit(format!("Now number {}.", to + 1), |l| {
            let k = l[i].keys.remove(at);
            l[i].keys.insert(to, k);
        });
        // the same track again, to move it further
        self.entry(i, to)
    }

    fn options_answer(mut self, i: usize, value: &str) -> Screen {
        let lists = self.desk.lists();
        let Some(l) = lists.get(i) else {
            return self.lists();
        };
        match value {
            RENAME => self.text("rename", i, format!("New name for {}", l.name)),
            DUPLICATE => self.create(&l.name, l.keys.clone()),
            UP | DOWN => {
                let to = if value == UP {
                    i.saturating_sub(1)
                } else {
                    (i + 1).min(lists.len() - 1)
                };
                self.edit(format!("Now number {}.", to + 1), |l| l.swap(i, to));
                self.options(to)
            }
            EXPORT => {
                match self.desk.export(self.card, i) {
                    Ok((file, left)) => {
                        self.say.push(format!("Saved as {file}."));
                        if left > 0 {
                            self.say.push(format!(
                                "! {} left out: missing, or part of a cue sheet",
                                tracks(left)
                            ));
                        }
                        self.say.push(
                            "Rebuild the library to list it in TAU as a library playlist.".into(),
                        );
                    }
                    Err(why) => self.say.push(format!("! {why}")),
                }
                self.options(i)
            }
            DELETE => Screen {
                ask: Ask::Choice {
                    name: self.name("delete", i, 0, ""),
                    query: format!(
                        "Delete {}? The music stays; Undo brings the playlist back",
                        l.name
                    ),
                    choices: vec![YES_DELETE.into(), NO.into()],
                },
                say: self.say,
            },
            _ => self.list(i, 0),
        }
    }

    fn hits_answer(mut self, target: usize, page: usize, from: &str, value: &str) -> Screen {
        if let Some(page) = Self::turn(value, page) {
            return self.hits(target, page, from);
        }
        match value {
            AGAIN => return self.text("find", target, FIND.into()),
            DONE => return self.added(target),
            _ => {}
        }
        let (found, _) = self.source(from);
        let on = self.chosen(target, &found);
        let one = picked(value).filter(|&i| i < found.len());
        let change: Vec<usize> = match one {
            Some(i) => vec![found[i]],
            None if value.starts_with("+ ") => (found.iter().zip(&on))
                .filter(|(_, on)| !**on)
                .map(|(&t, _)| t)
                .collect(),
            None => return self.back_from(target, from),
        };
        let remove = one.is_some_and(|i| on[i]);
        let what = |n: usize| match change[..] {
            [t] => self.desk.label(t),
            _ => tracks(n),
        };
        let done = if remove { "Removed" } else { "Added" };
        if target == 0 {
            let say = format!("{done} {}.", what(change.len()));
            for &t in &change {
                self.desk.set_favorite(t, !remove);
            }
            self.save(say);
            return self.hits(target, page, from);
        }
        let list = target - 1;
        let mut keys = self.keys(&change);
        if !remove {
            keys.truncate(self.desk.room(Some(list)));
            if keys.is_empty() {
                self.say.push(FULL.into());
                return self.hits(target, page, from);
            }
        }
        let say = format!("{done} {}.", what(keys.len()));
        self.edit(say, |l| {
            let Some(l) = l.get_mut(list) else { return };
            if !remove {
                l.keys.extend(keys);
            } else if let Some(at) = l.keys.iter().rposition(|k| keys.contains(k)) {
                // the last one, when it is in there twice
                l.keys.remove(at);
            }
        });
        self.hits(target, page, from)
    }

    /// Back to where the source was picked, on its page.
    fn back_from(self, target: usize, from: &str) -> Screen {
        let artists = from.starts_with('r');
        if !artists && !from.starts_with('a') {
            return self.sources(target);
        }
        let groups = self.desk.groups(artists);
        let at = groups.iter().position(|g| from[1..] == g.0.to_string());
        self.groups(target, artists, at.unwrap_or(0) / PAGE)
    }
}

/// "Name (12 tracks)": a long name is cut, the count stays.
fn with_count(name: &str, count: &str) -> String {
    let room = WIDTH.saturating_sub(count.chars().count() + 3);
    if name.chars().count() <= room {
        return format!("{name} ({count})");
    }
    let cut: String = name.chars().take(room.saturating_sub(1)).collect();
    format!("{}… ({count})", cut.trim_end())
}

const TICK: &str = "✓ ";
const FULL: &str = "It is full: a playlist holds 300 tracks, and all together have a limit too.";
const CALL_IT: &str = "Call it ";
const FIND: &str = "Find tracks: part of a title, artist, album or folder";

#[cfg(test)]
mod tests;
