//! TAU card logic for the Pocket Sync plugin.
//!
//! Everything here works on a plain directory (the card root) and knows nothing about the plugin host, so it is
//! tested natively and then used unchanged inside the WebAssembly plugin. The plugin crate only turns it into menus.

pub mod covers;
pub mod library;
pub mod lyrics;
pub mod names;
pub mod progress;
pub mod rebuild;
pub mod report;
pub mod scan;
pub mod track_key;
pub mod user_state;

pub use scan::{Format, Kind, Limits, Report, classify, scan};

/// Everything the Check says: the scan, the covers a rebuild could make, and each TAU core's favorites. Writes nothing.
pub fn check(card: &std::path::Path, backups: &std::path::Path) -> Report {
    let mut r = scan(card, Limits::default());
    if r.albums_with_cover < r.albums {
        r.covers_to_make = covers::plan(card).ok().map(|p| p.to_make.len() as u64);
    }
    r.user_files = user_state::inspect(card, backups);
    r
}
