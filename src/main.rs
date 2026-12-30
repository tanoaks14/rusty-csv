use rusty_csv::{Config, domain};

// ALLOW: CLI binary prints its primary output to stdout.
#[allow(clippy::print_stdout)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cfg = Config::from_env()?;
    let msg = domain::greet(&cfg.app_name)?;
    println!("{msg}");
    Ok(())
}
