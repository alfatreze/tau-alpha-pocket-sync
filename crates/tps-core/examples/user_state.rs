//! `cargo run -p tps-core --example user_state -- <tau-user.bin> <old.tdb> <new.tdb> <out>`: moves a copy of a favorites
//! file to another library, to compare with Tau Alpha's `tools/user_state.py rebase`.
fn main() -> std::io::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let [user, old, new, out] = a.as_slice() else {
        eprintln!("usage: user_state <tau-user.bin> <old.tdb> <new.tdb> <out>");
        std::process::exit(2);
    };
    let read = std::fs::read;
    match tps_core::user_state::rebase_file(&read(user)?, &read(old)?, &read(new)?) {
        Some(b) => std::fs::write(out, b),
        None => {
            println!("nothing written");
            Ok(())
        }
    }
}
