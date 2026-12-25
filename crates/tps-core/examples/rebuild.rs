//! `cargo run -p tps-core --example rebuild -- <card folder> <backup folder> [--write]`: the plugin's rebuild on a folder (the plan is
//! printed; with `--write` the library and covers are written, no renames).
use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [card, backups, ..] = args.as_slice() else {
        eprintln!("usage: rebuild <card folder> <backup folder> [--write]");
        std::process::exit(2);
    };
    let (card, backups) = (Path::new(card), Path::new(backups));
    match tps_core::library::plan(card, backups, &mut |_, _, _| {}) {
        Ok(p) => print!("{}", tps_core::library::render_plan(&p)),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    }
    if args.iter().any(|a| a == "--write") {
        match tps_core::library::run(card, &mut |_, _, _| {}, false, backups) {
            Ok(d) => print!("{}", tps_core::library::render_done(&d)),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    }
}
