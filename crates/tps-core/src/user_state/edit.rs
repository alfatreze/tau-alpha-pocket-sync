//! Editing one TAU core's favorites and playlists (`USER_STATE_FILE_SPEC.md` section 12).
//!
//! A [`Desk`] is the file, opened together with the library it belongs to. Every [`Desk::save`] is one new generation of
//! the file, written after a copy went to the computer; the example files in `tests/golden/user_state/edits` must come
//! out byte for byte.

use super::*;
use unicode_normalization::UnicodeNormalization;

pub const MAX_LISTS: usize = 32;
pub const MAX_TRACKS: usize = 300;
pub const MAX_NAME: usize = 31;
/// What a reader accepts, and what an edit may make: the rest is kept for the themes made on the Pocket.
const LISTS_READ: usize = 10156;
const LISTS_WRITE: usize = 9420;
/// How long the daily copies stay, besides the newest `KEEP_BACKUPS`.
const KEEP_DAYS: u64 = 30;
const DAY: u64 = 86400;
/// Copies made before an edit; `user-data` has those made before a rebuild.
const EDITS: &str = "user-edits";
const SETS: [&str; 2] = [EDITS, "user-data"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct List {
    pub name: String,
    pub keys: Vec<u64>,
}

/// The playlists section: the lists and the number the next "Playlist N" gets.
fn unpack(b: &[u8]) -> Option<(Vec<List>, u16)> {
    if b.is_empty() {
        return Some((Vec::new(), 1));
    }
    if b.len() < 4 || b.len() > LISTS_READ || b[0] != 1 || usize::from(b[1]) > MAX_LISTS {
        return None;
    }
    let (mut at, mut lists) = (4, Vec::new());
    for _ in 0..b[1] {
        let head = b.get(at..at + 4)?;
        let (name, tracks) = (usize::from(head[0]), usize::from(u16_at(head, 2)));
        if name == 0 || name > MAX_NAME || tracks > MAX_TRACKS {
            return None;
        }
        at += 4;
        let text = b.get(at..at + name)?;
        let (keys, _) = b.get(at + name..at + name + 6 * tracks)?.as_chunks::<6>();
        lists.push(List {
            name: text.iter().map(|&c| char::from(c)).collect(),
            keys: keys
                .iter()
                .map(|k| u64::from_le_bytes([k[0], k[1], k[2], k[3], k[4], k[5], 0, 0]))
                .collect(),
        });
        at += name + 6 * tracks;
    }
    (at == b.len()).then_some((lists, u16_at(b, 2)))
}

fn pack(lists: &[List], next: u16) -> Result<Vec<u8>, String> {
    if lists.len() > MAX_LISTS {
        return Err(format!("TAU keeps {MAX_LISTS} playlists at most."));
    }
    let mut b = vec![1, lists.len() as u8];
    b.extend_from_slice(&next.to_le_bytes());
    for l in lists {
        if l.keys.len() > MAX_TRACKS {
            return Err(format!("A playlist holds {MAX_TRACKS} tracks at most."));
        }
        let name = latin1(&l.name)?;
        b.extend_from_slice(&[name.len() as u8, 0]);
        b.extend_from_slice(&(l.keys.len() as u16).to_le_bytes());
        b.extend_from_slice(&name);
        for &k in &l.keys {
            b.extend_from_slice(&crate::track_key::to_stored(k));
        }
    }
    if b.len() > LISTS_WRITE {
        return Err("There is no room for that: all playlists together are too long.".into());
    }
    Ok(b)
}

fn latin1(name: &str) -> Result<Vec<u8>, String> {
    let bytes: Option<Vec<u8>> = name
        .chars()
        .map(|c| u8::try_from(u32::from(c)).ok().filter(|_| !c.is_control()))
        .collect();
    match bytes {
        None => Err("TAU can't show some of those characters in a playlist name.".into()),
        Some(b) if b.is_empty() => Err("A playlist needs a name.".into()),
        Some(b) if b.len() > MAX_NAME => Err(format!(
            "A playlist name has {MAX_NAME} characters at most."
        )),
        Some(b) => Ok(b),
    }
}

/// A name as typed, ready for the file, or why it cannot be used.
pub fn name_of(typed: &str) -> Result<String, String> {
    let name: String = typed.trim().nfc().collect();
    latin1(&name).map(|_| name)
}

/// A copy of the file on the computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Copy {
    /// Its folder, relative to the backups.
    pub set: String,
    /// Seconds since 1970, UTC.
    pub when: u64,
    pub favorites: usize,
    pub playlists: usize,
}

pub struct Desk {
    path: PathBuf,
    rel: String,
    backups: PathBuf,
    data: Vec<u8>,
    current: Option<Generation>,
    index: Vec<u8>,
    ix: Index,
    lib: Library,
    tables: Tables,
    sovf: Vec<u8>,
    lists: Vec<u8>,
}

impl Desk {
    /// Opens the file `rel` (relative to the card). Refuses, with the reason, whatever must not be edited.
    pub fn open(card: &Path, backups: &Path, rel: &str) -> Result<Desk, String> {
        let index = fs::read(card.join(MEDIA_ROOT).join(INDEX_NAME))
            .map_err(|_| "There is no library on the card yet. Run Rebuild first.")?;
        let (Ok(ix), Some(lib)) = (parse(&index), Library::read(&index)) else {
            return Err("The library on the card can't be read. Run Rebuild first.".into());
        };
        let path = card.join(rel);
        let data = fs::read(&path).map_err(|e| format!("Could not read the file ({e})."))?;
        let current = match read(&data) {
            Parsed::Ok(g) => Some(g),
            Parsed::Empty => None,
            Parsed::Newer => return Err("A newer TAU saved this. Update the plugin.".into()),
            Parsed::Damaged | Parsed::WrongSize => {
                return Err("The file is damaged. Run Check for details.".into());
            }
        };
        if let Some(g) = &current
            && (g.build != 0 && g.build != lib.build
                || !matches!(rebase(&data, g, None, &lib), Ok(None)))
        {
            return Err("The library changed since TAU saved this. Run Rebuild first.".into());
        }
        let blank = Generation {
            bank: 1,
            seq: 0,
            build: lib.build,
            sections: Vec::new(),
        };
        let g = current.as_ref().unwrap_or(&blank);
        let desk = Desk {
            tables: Tables {
                favs: g.fixed(FAVS),
                stat: g.fixed(STAT),
            },
            sovf: g.fixed(SOVF),
            lists: section(g, PLST),
            path,
            rel: rel.into(),
            backups: backups.into(),
            data,
            current,
            index,
            ix,
            lib,
        };
        if unpack(&desk.lists).is_none() {
            return Err("The playlists in the file are damaged. Nothing was changed.".into());
        }
        Ok(desk)
    }

    /// Changes with every save: what a menu was made from.
    pub fn version(&self) -> u32 {
        self.current.as_ref().map_or(0, |g| g.seq)
    }

    // ---- the library ----

    pub fn tracks(&self) -> usize {
        self.lib.keys.len()
    }

    pub fn key(&self, track: usize) -> Option<u64> {
        self.lib.keys.get(track).copied()
    }

    /// The one track with this key; `None` when it is missing or two have it.
    pub fn track(&self, key: u64) -> Option<usize> {
        self.lib.track(key)
    }

    fn text(&self, section: &str, record: usize, at: usize) -> String {
        let base = self.ix.sections[section].0 + record + at;
        self.ix
            .pool_text(u32_at(&self.ix.data, base))
            .unwrap_or_default()
    }

    /// (title, artist, album) as TAU shows them.
    pub fn words(&self, track: usize) -> (String, String, String) {
        let title = self.text("tracks", track * 16, 0);
        let album = usize::from(u16_at(
            &self.ix.data,
            self.ix.sections["tracks"].0 + track * 16 + 12,
        ));
        let artist = usize::from(u16_at(
            &self.ix.data,
            self.ix.sections["albums"].0 + album * 20 + 8,
        ));
        (
            title,
            self.text("artists", artist * 8, 0),
            self.text("albums", album * 20, 0),
        )
    }

    /// "Title - Artist".
    pub fn label(&self, track: usize) -> String {
        let (title, artist, _) = self.words(track);
        if artist.is_empty() {
            title
        } else {
            format!("{title} - {artist}")
        }
    }

    /// The albums (or the artists) by name, each with its tracks in TAU's order: (number in the library, name, tracks).
    pub fn groups(&self, artists: bool) -> Vec<(usize, String, Vec<usize>)> {
        let d = &self.ix.data;
        let artist_of =
            |album: usize| usize::from(u16_at(d, self.ix.sections["albums"].0 + album * 20 + 8));
        let mut all: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
        for t in 0..self.tracks() {
            let album = usize::from(u16_at(d, self.ix.sections["tracks"].0 + t * 16 + 12));
            let id = if artists { artist_of(album) } else { album };
            all.entry(id).or_default().push(t);
        }
        let mut out: Vec<_> = all
            .into_iter()
            .map(|(id, tracks)| {
                let name = if artists {
                    self.text("artists", id * 8, 0)
                } else {
                    let (name, artist) = (
                        self.text("albums", id * 20, 0),
                        self.text("artists", artist_of(id) * 8, 0),
                    );
                    if artist.is_empty() {
                        name
                    } else {
                        format!("{name} - {artist}")
                    }
                };
                (id, name, tracks)
            })
            .collect();
        out.sort_by_cached_key(|g| (g.1.to_lowercase(), g.0));
        out
    }

    /// The path under the media folder.
    pub fn file(&self, track: usize) -> Option<String> {
        let path = track_path(&self.ix, u16::try_from(track).ok()?).ok()?;
        Some(path.strip_prefix(&format!("/{MEDIA_ROOT}/"))?.to_string())
    }

    /// The tracks with every word of `text` in their title, artist, album or path; capitals and accents don't matter.
    pub fn find(&self, text: &str) -> Vec<usize> {
        let plain = |s: &str| -> String {
            s.nfd()
                .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
                .flat_map(char::to_lowercase)
                .collect()
        };
        let words: Vec<String> = plain(text).split_whitespace().map(String::from).collect();
        if words.is_empty() {
            return Vec::new();
        }
        (0..self.tracks())
            .filter(|&t| {
                let (title, artist, album) = self.words(t);
                let file = self.file(t).unwrap_or_default();
                let all = plain(&format!("{title}\n{artist}\n{album}\n{file}"));
                words.iter().all(|w| all.contains(w.as_str()))
            })
            .collect()
    }

    /// The playlists of the library itself (made from `.m3u` files): name and tracks.
    pub fn library_lists(&self) -> Vec<(String, Vec<usize>)> {
        let at = self.ix.sections["playlists"].0;
        let n = usize::from(self.ix.counts.playlists);
        let d = &self.ix.data;
        (0..n)
            .map(|i| {
                let first = usize::from(u16_at(d, at + 8 * i + 4));
                let count = usize::from(u16_at(d, at + 8 * i + 6));
                (
                    self.text("playlists", 8 * i, 0),
                    (first..first + count)
                        .map(|k| usize::from(u16_at(d, at + 8 * n + 2 * k)))
                        .collect(),
                )
            })
            .collect()
    }

    // ---- favorites and statistics ----

    pub fn favorites(&self) -> Vec<usize> {
        (0..self.tracks())
            .filter(|&t| self.tables.get(t).fav)
            .collect()
    }

    pub fn is_favorite(&self, track: usize) -> bool {
        self.tables.get(track).fav
    }

    pub fn set_favorite(&mut self, track: usize, on: bool) {
        if track < self.tracks() {
            let v = self.tables.get(track);
            self.tables.set(track, Values { fav: on, ..v });
        }
    }

    /// Seconds listened, all tracks together.
    pub fn listened(&self) -> u32 {
        u32_at(&self.tables.stat, 0)
    }

    /// (track, times played), the most played first.
    pub fn played(&self) -> Vec<(usize, u8)> {
        let mut v: Vec<(usize, u8)> = (0..self.tracks())
            .map(|t| (t, self.tables.get(t).plays))
            .filter(|p| p.1 > 0)
            .collect();
        v.sort_by_key(|&(t, n)| (u8::MAX - n, t));
        v
    }

    // ---- playlists ----

    fn all(&self) -> (Vec<List>, u16) {
        unpack(&self.lists).unwrap_or((Vec::new(), 1))
    }

    pub fn lists(&self) -> Vec<List> {
        self.all().0
    }

    /// The name a new playlist gets when none is typed.
    pub fn default_name(&self) -> String {
        format!("Playlist {}", self.all().1)
    }

    /// `name`, or `name 2`, `name 3`, ... when a playlist has it already; cut to fit.
    pub fn free_name(&self, name: &str) -> String {
        let lists = self.lists();
        let cut = |n: usize| -> String { name.chars().take(n).collect::<String>().trim().into() };
        let mut out = cut(MAX_NAME);
        let mut n = 2;
        while lists.iter().any(|l| l.name == out) {
            out = format!("{} {n}", cut(MAX_NAME - 3));
            n += 1;
        }
        out
    }

    /// A new playlist at the end; returns its position.
    pub fn create(&mut self, name: &str, keys: Vec<u64>) -> Result<usize, String> {
        let (mut lists, next) = self.all();
        lists.push(List {
            name: name.into(),
            keys,
        });
        self.lists = pack(&lists, next.wrapping_add(1))?;
        Ok(lists.len() - 1)
    }

    /// Changes the playlists; an edit that breaks a limit changes nothing.
    pub fn change(&mut self, edit: impl FnOnce(&mut Vec<List>)) -> Result<(), String> {
        let (mut lists, next) = self.all();
        edit(&mut lists);
        self.lists = pack(&lists, next)?;
        Ok(())
    }

    /// How many more tracks fit in playlist `i` (`None`: in a new one with a full-length name).
    pub fn room(&self, i: Option<usize>) -> usize {
        let used = self.lists.len().max(4);
        let left = LISTS_WRITE.saturating_sub(used);
        match i {
            Some(i) => {
                let have = self.lists().get(i).map_or(MAX_TRACKS, |l| l.keys.len());
                (left / 6).min(MAX_TRACKS.saturating_sub(have))
            }
            None if self.lists().len() >= MAX_LISTS => 0,
            None => (left.saturating_sub(4 + MAX_NAME) / 6).min(MAX_TRACKS),
        }
    }

    /// Writes playlist `i` as an `.m3u` file in the media folder, never over a file that is there. Returns the file name
    /// and how many tracks had to be left out (missing ones, and tracks of a cue sheet: a plain file cannot name them).
    pub fn export(&self, card: &Path, i: usize) -> Result<(String, usize), String> {
        let lists = self.lists();
        let list = lists.get(i).ok_or("That playlist is gone.")?;
        let files: Vec<String> = list
            .keys
            .iter()
            .filter_map(|&k| self.track(k))
            .filter(|&t| self.ix.track_flags(t as u16) & TF_CUE == 0)
            .filter_map(|t| self.file(t))
            .collect();
        if files.is_empty() {
            return Err("There is no track in it that an .m3u file can name.".into());
        }
        let safe: String = list
            .name
            .chars()
            .map(|c| if "<>:\"/\\|?*".contains(c) { '_' } else { c })
            .collect();
        let safe = safe.trim_matches(['.', ' ']);
        let safe = if safe.is_empty() { "Playlist" } else { safe };
        let root = card.join(MEDIA_ROOT);
        let name = (1..)
            .map(|n| match n {
                1 => format!("{safe}.m3u"),
                n => format!("{safe} {n}.m3u"),
            })
            .find(|n| fs::symlink_metadata(root.join(n)).is_err())
            .unwrap_or_default();
        let mut text = String::from("#EXTM3U\n");
        for f in &files {
            text.push_str(&format!("/{f}\n"));
        }
        write_checked(&root.join(&name), text.as_bytes())
            .map_err(|e| format!("Could not write {name}: {e}"))?;
        Ok((name, list.keys.len() - files.len()))
    }

    // ---- saving, and going back ----

    fn sections(&self) -> Vec<([u8; 4], Vec<u8>)> {
        let known = [FAVS.0, STAT.0, SOVF.0, PLST];
        let mut s = vec![
            (FAVS.0, self.tables.favs.clone()),
            (STAT.0, self.tables.stat.clone()),
            (SOVF.0, self.sovf.clone()),
            (PLST, self.lists.clone()),
        ];
        s.extend(
            self.current
                .iter()
                .flat_map(|g| g.sections.iter())
                .filter(|(i, _)| !known.contains(i))
                .cloned(),
        );
        s
    }

    /// The whole file with the edits, and the half that changes; `None` when they change nothing.
    fn file_now(&self) -> Result<Option<(Vec<u8>, usize)>, String> {
        let sections = self.sections();
        let same = match &self.current {
            Some(g) => {
                g.fixed(FAVS) == self.tables.favs
                    && g.fixed(STAT) == self.tables.stat
                    && g.fixed(SOVF) == self.sovf
                    && section(g, PLST) == self.lists
            }
            None => sections.iter().all(|(_, p)| p.iter().all(|&b| b == 0)),
        };
        if same {
            return Ok(None);
        }
        let (bank, seq) = self
            .current
            .as_ref()
            .map_or((0, 1), |g| (1 - g.bank, g.seq.wrapping_add(1)));
        let new = write_generation(seq, self.lib.build, &sections)
            .ok_or("The file is full. Nothing was changed.")?;
        let mut out = self.data.clone();
        out[bank * BANK..(bank + 1) * BANK].copy_from_slice(&new);
        Ok(Some((out, bank)))
    }

    /// Copies the file (and the library it belongs to) to the computer, then writes the edits. `false`: nothing changed.
    pub fn save(&mut self) -> Result<bool, String> {
        let Some((new, bank)) = self.file_now()? else {
            return Ok(false);
        };
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        self.back_up(secs)
            .map_err(|e| format!("Could not make a backup ({e}). Nothing was changed."))?;
        put(&self.path, &new, bank).map_err(|e| {
            format!("Could not write ({e}). What TAU had saved before is still there.")
        })?;
        self.current = match read(&new) {
            Parsed::Ok(g) => Some(g),
            _ => return Err("The new file could not be read back.".into()),
        };
        self.data = new;
        Ok(true)
    }

    fn back_up(&self, secs: u64) -> std::io::Result<()> {
        write_checked(&kept_library(&self.backups, self.lib.build), &self.index)?;
        let sets = self.backups.join(EDITS);
        let set = (0..100)
            .map(|n| sets.join(format!("{secs:012}-{n:02}")))
            .find(|p| !p.exists())
            .ok_or_else(|| std::io::Error::other("too many copies in one second"))?;
        write_checked(&set.join(&self.rel), &self.data)?;
        prune_by_day(&sets, secs);
        prune(&self.backups.join("libraries"));
        Ok(())
    }

    /// The copies of this file on the computer, the newest first.
    pub fn copies(&self) -> Vec<Copy> {
        let mut out = Vec::new();
        for kind in SETS {
            for (set, when) in sets(&self.backups.join(kind)) {
                let Ok(data) = fs::read(self.backups.join(kind).join(&set).join(&self.rel)) else {
                    continue;
                };
                let (favorites, playlists) = match read(&data) {
                    Parsed::Empty => (0, 0),
                    Parsed::Ok(g) => (
                        g.fixed(FAVS).iter().map(|b| b.count_ones() as usize).sum(),
                        unpack(&section(&g, PLST)).map_or(0, |(l, _)| l.len()),
                    ),
                    _ => continue,
                };
                out.push(Copy {
                    set: format!("{kind}/{set}"),
                    when,
                    favorites,
                    playlists,
                });
            }
        }
        out.sort_by(|a, b| {
            let id = |c: &Copy| c.set.rsplit('/').next().unwrap_or_default().to_string();
            id(b).cmp(&id(a))
        });
        out
    }

    /// Takes favorites, statistics and playlists from a copy (moved to the library on the card when that has changed);
    /// everything else in the file stays. Call `save` to write it.
    pub fn restore(&mut self, set: &str) -> Result<(), String> {
        let gone = "That backup can't be read.";
        if !self.copies().iter().any(|c| c.set == set) {
            return Err(gone.into());
        }
        let data = fs::read(self.backups.join(set).join(&self.rel)).map_err(|_| gone)?;
        self.take(&data)
    }

    fn take(&mut self, data: &[u8]) -> Result<(), String> {
        let gone = "That backup can't be read.";
        let mut g = match read(data) {
            Parsed::Ok(g) => g,
            Parsed::Empty => {
                self.tables.favs.fill(0);
                self.tables.stat.fill(0);
                self.sovf.fill(0);
                self.lists.clear();
                return Ok(());
            }
            _ => return Err(gone.into()),
        };
        let old = fs::read(kept_library(&self.backups, g.build))
            .ok()
            .and_then(|b| Library::read(&b));
        match rebase(data, &g, old.as_ref(), &self.lib) {
            Ok(None) => {}
            Ok(Some((moved, _))) => {
                let Parsed::Ok(m) = read(&moved) else {
                    return Err(gone.into());
                };
                g = m;
            }
            Err(_) => {
                return Err("The library that backup belongs to is not known any more.".into());
            }
        }
        let lists = section(&g, PLST);
        if unpack(&lists).is_none() {
            return Err(gone.into());
        }
        self.tables.favs = g.fixed(FAVS);
        self.tables.stat = g.fixed(STAT);
        self.sovf = g.fixed(SOVF);
        self.lists = lists;
        Ok(())
    }
}

fn section(g: &Generation, id: [u8; 4]) -> Vec<u8> {
    g.sections
        .iter()
        .find(|(i, _)| *i == id)
        .map_or_else(Vec::new, |(_, p)| p.clone())
}

/// The copies in one of the plugin's backup folders: (folder name, when), the oldest first.
fn sets(dir: &Path) -> Vec<(String, u64)> {
    let mut v: Vec<(String, u64)> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let when = name.split('-').next()?.parse().ok()?;
            Some((name, when))
        })
        .collect();
    v.sort();
    v
}

/// Keeps the newest copies, and besides them the last one of each day for a month.
fn prune_by_day(dir: &Path, now: u64) {
    let all = sets(dir);
    let recent = all.len().saturating_sub(KEEP_BACKUPS);
    for (i, (name, when)) in all.iter().enumerate().take(recent) {
        let last_of_day = all[i + 1].1 / DAY != when / DAY;
        if !(last_of_day && when + KEEP_DAYS * DAY > now) {
            let _ = fs::remove_dir_all(dir.join(name));
        }
    }
}

#[cfg(test)]
mod tests;
