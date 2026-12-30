// ALLOW: CLI binary prints its primary output to stdout.
#[allow(clippy::print_stdout)]
fn main() {
    println!(
        "rusty-csv v{} — AI-first spreadsheet engine (P1 storage slice)",
        env!("CARGO_PKG_VERSION")
    );
}
