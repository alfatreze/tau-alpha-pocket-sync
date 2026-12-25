//! `cargo run -p tps-core --example check -- <card folder> [<backup folder>]`: prints the plugin's Check text for a folder.
use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let card = Path::new(args.first().expect("usage: check <card folder>"));
    let backups = Path::new(args.get(1).map_or("tau-backups", |s| s));
    print!(
        "{}",
        tps_core::report::render(&tps_core::check(card, backups))
    );
}
