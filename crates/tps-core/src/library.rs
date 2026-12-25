//! "Update Library" as the user sees it: one reviewed step that does only what is needed.
//!
//! The name sidecar is part of the library (written with the index whenever names need it). The album covers are made
//! first, because the index records which albums have a cover file. Files whose names the Pocket cannot open are
//! skipped unless the caller asks for them to be renamed (see `names`).

use std::path::Path;

use crate::progress::{Progress, Step};
use crate::rebuild::Error;
use crate::report::{header, plural, praise};
use crate::{covers, lyrics, names, rebuild, user_state};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub library: rebuild::Plan,
    pub covers: covers::Plan,
    /// Files that could be renamed so the Pocket can open them (asked, never done unasked).
    pub renames: Option<names::Plan>,
    /// Favorites and statistics of every TAU core on the card.
    pub user_files: Vec<user_state::UserFile>,
    /// The words of the songs.
    pub lyrics: lyrics::Plan,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    pub renamed: usize,
    pub covers_written: usize,
    pub covers_failed: Vec<(String, String)>,
    /// `None` when the library was already what a rebuild would write and no cover was made.
    pub library: Option<rebuild::Done>,
    /// The favorites and statistics files that were moved to the library, or could not be.
    pub user_files: Vec<user_state::Synced>,
    pub lyrics: lyrics::Done,
}

impl Plan {
    /// Nothing to write at all: the library is current, every album that can have a cover has one, no name to fix.
    pub fn nothing_to_do(&self) -> bool {
        self.library.up_to_date
            && self.covers.to_make.is_empty()
            && self.renames.is_none()
            && !self.lyrics.to_write
            && !self
                .user_files
                .iter()
                .any(|f| f.state == user_state::State::Waiting)
    }

    /// The card's library holds cue tracks or chapters, which this plugin cannot write: nothing may be written.
    pub fn blocked(&self) -> bool {
        self.library.blocked()
    }
}

/// Reads the tags, the folders and the names and says what would be written. Writes nothing. `backups` is the
/// plugin's folder on the computer.
pub fn plan(card: &Path, backups: &Path, progress: &mut Progress) -> Result<Plan, Error> {
    let library = read(card, progress)?.plan();
    Ok(Plan {
        lyrics: lyrics::plan(card, &library.files),
        library,
        covers: covers::plan(card)?,
        renames: names::plan(card)?,
        user_files: user_state::inspect(card, backups),
    })
}

fn read(card: &Path, progress: &mut Progress) -> Result<rebuild::Music, Error> {
    progress(Step::Read, 0, 1);
    let mut last = (0, 0);
    let music = rebuild::read(card, &mut |done, total| {
        last = (done, total);
        progress(Step::Read, done, total);
    })?;
    // the reader does not count for every kind of card
    if last.1 == 0 || last.0 < last.1 {
        progress(Step::Read, 1, 1);
    }
    Ok(music)
}

/// A step without a count.
fn step<T>(progress: &mut Progress, which: Step, work: impl FnOnce() -> T) -> T {
    progress(which, 0, 1);
    let done = work();
    progress(which, 1, 1);
    done
}

/// Does only what is needed. With `rename` the files with names the Pocket cannot open are renamed first, with a backup
/// of what changes in `backups` (a folder that is not on the card); without it they are left out. Then the missing
/// covers are made, then the library is written when it is not current or a cover was made (the index changes with
/// the covers). A cover that fails is listed and skipped. If the library fails, the covers already made stay.
///
/// The lyrics come last and never stop the rest.
///
/// The favorites and the old library are copied to `backups` before anything else, and moved to whatever library is on
/// the card at the end, also when a step in between failed (the renames write a library of their own).
pub fn run(
    card: &Path,
    progress: &mut Progress,
    rename: bool,
    backups: &Path,
) -> Result<Done, Error> {
    let music = read(card, progress)?;
    let first = music.plan();
    if first.blocked() {
        return Err(Error::Failed(rebuild::cue_blocked(&first.v1_cores)));
    }
    let favorites = user_state::inspect(card, backups)
        .iter()
        .any(user_state::UserFile::has_data);
    let kept = |which, progress: &mut Progress| {
        if favorites {
            progress(which, 0, 1);
            progress(which, 1, 1);
        }
    };
    user_state::back_up(card, backups)?;
    kept(Step::BackUp, progress);
    let done = write(card, music, first.up_to_date, progress, rename, backups);
    let user_files = user_state::sync(card, backups);
    kept(Step::Favorites, progress);
    let done = done?;
    Ok(Done {
        user_files,
        lyrics: if lyrics::wanted(card) {
            step(progress, Step::Lyrics, || lyrics::run(card))
        } else {
            lyrics::Done::default()
        },
        ..done
    })
}

fn write(
    card: &Path,
    mut music: rebuild::Music,
    mut up_to_date: bool,
    progress: &mut Progress,
    rename: bool,
    backups: &Path,
) -> Result<Done, Error> {
    let mut renamed = 0;
    if rename && let Some(np) = names::plan(card)? {
        renamed = step(progress, Step::Names, || names::run(card, &np, backups))?;
        music = read(card, progress)?;
        up_to_date = music.plan().up_to_date;
    }
    let (covers_written, covers_failed) =
        covers::write_all(card, &mut |i, n| progress(Step::Covers, i, n))?;
    if up_to_date && covers_written == 0 {
        return Ok(Done {
            renamed,
            covers_written,
            covers_failed,
            library: None,
            user_files: Vec::new(),
            lyrics: lyrics::Done::default(),
        });
    }
    let failed = |e| match e {
        Error::Failed(m) if covers_written > 0 => Error::Failed(format!(
            "{m} The {covers_written} covers made before it were kept."
        )),
        other => other,
    };
    if covers_written > 0 {
        // the index says which albums have a cover file
        music = read(card, progress).map_err(failed)?;
    }
    let library = step(progress, Step::Library, || music.write()).map_err(failed)?;
    Ok(Done {
        renamed,
        covers_written,
        covers_failed,
        library: Some(library),
        user_files: Vec::new(),
        lyrics: lyrics::Done::default(),
    })
}

/// The plan as short lines under one heading.
pub fn render_plan(p: &Plan) -> String {
    if p.blocked() {
        let mut o = format!("{}\n", header("PLAN"));
        for l in rebuild::plan_lines(&p.library, false) {
            o.push_str(&format!("  {l}\n"));
        }
        o.push_str("  Nothing will be written.\n");
        return o;
    }
    if p.nothing_to_do() {
        return format!("{}\n  ♪ {}\n", header("✓ UP TO DATE"), praise());
    }
    let mut lines = rebuild::plan_lines(&p.library, p.renames.is_some());
    lines.extend(covers::plan_lines(&p.covers));
    let replaced = !p.library.up_to_date || !p.covers.to_make.is_empty() || p.renames.is_some();
    lines.extend(user_state::plan_lines(&p.user_files, replaced));
    lines.extend(lyrics::plan_lines(&p.lyrics));
    if let Some(n) = &p.renames {
        lines.push(format!(
            "! {} can't be opened by the Pocket:",
            plural(n.files.len() as u64, "file name", "file names")
        ));
        for (from, to) in n.files.iter().take(3) {
            lines.push(format!("    {from} -> {to}"));
        }
        if n.files.len() > 3 {
            lines.push(format!("    ... and {} more", n.files.len() - 3));
        }
    }
    let mut o = format!("{}\n", header("PLAN"));
    for l in lines {
        o.push_str(&format!("  {l}\n"));
    }
    o
}

pub fn render_done(d: &Done) -> String {
    let mut o = format!("{}\n", header("✓ DONE"));
    if d.renamed > 0 {
        o.push_str(&format!(
            "  Renamed: {}\n",
            plural(d.renamed as u64, "name", "names")
        ));
    }
    match &d.library {
        Some(l) => {
            for line in rebuild::done_lines(l) {
                o.push_str(&format!("  {line}\n"));
            }
        }
        None => o.push_str("  Library: up to date\n"),
    }
    if d.covers_written > 0 {
        o.push_str(&format!("  Covers: {} written\n", d.covers_written));
    }
    o.push_str(&covers::render_failed(&d.covers_failed));
    for line in user_state::done_lines(&d.user_files)
        .into_iter()
        .chain(lyrics::done_lines(&d.lyrics))
    {
        o.push_str(&format!("  {line}\n"));
    }
    o
}

#[cfg(test)]
mod tests;
