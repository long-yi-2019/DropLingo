//! Offline planner and explicit, budgeted prompt comparison. Never edits a game.
mod lab;
fn main() {
    if let Err(e) = lab::run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
