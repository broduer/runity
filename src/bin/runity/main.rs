//! Command-line interface for Runity: project scaffolding, playback, showcase generation,
//! feature listing and a terminal scene editor.

mod artifacts;
mod cli;
mod demo;
mod edit;
mod features;
mod project;
mod run_cmd;
mod showcase;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(error) = cli::run(&args) {
        eprintln!("Error: {error}");
        std::process::exit(1);
    }
}
