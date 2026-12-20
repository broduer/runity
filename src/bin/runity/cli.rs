//! Argument parsing, help text and command dispatch.

use crate::demo::cmd_demo;
use crate::edit::cmd_edit;
use crate::features::print_features;
use crate::project::cmd_new;
use crate::run_cmd::cmd_run;
use crate::VERSION;

fn print_help() {
    println!("Runity {VERSION} - a Unity-style game engine in Rust");
    println!();
    println!("USAGE:");
    println!("  runity new <dir> [--template 3d|2d|empty]");
    println!(
        "  runity run <project> [--frames N] [--render <png>] [--width W] [--height H] [--dt S]"
    );
    println!("  runity demo [--out <dir>] [--width W] [--height H]");
    println!("  runity features");
    println!("  runity edit <scene> [--script <file>]");
    println!("  runity version");
    println!("  runity help");
    println!();
    println!("EXAMPLES:");
    println!("  runity new my_game --template 3d");
    println!("  runity run my_game --frames 120 --render frame.png");
    println!("  runity demo --out showcase");
    println!("  runity edit scene.runity.json --script commands.txt");
}

pub(crate) fn run(args: &[String]) -> Result<(), String> {
    let Some(command) = args.first().map(|s| s.as_str()) else {
        print_help();
        return Ok(());
    };
    let rest = &args[1..];
    match command {
        "version" | "--version" | "-V" => {
            println!("runity {VERSION}");
            Ok(())
        }
        "help" | "--help" | "-h" => {
            print_help();
            Ok(())
        }
        "features" => {
            print_features();
            Ok(())
        }
        "new" => cmd_new(rest),
        "run" => cmd_run(rest),
        "demo" => cmd_demo(rest),
        "edit" => cmd_edit(rest),
        other => Err(format!(
            "unknown command '{other}'. Run 'runity help' for usage."
        )),
    }
}

pub(crate) fn flag_value(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

pub(crate) fn parse_usize_flag(
    args: &[String],
    name: &str,
    default: usize,
) -> Result<usize, String> {
    match flag_value(args, name) {
        None => Ok(default),
        Some(value) => value
            .parse::<usize>()
            .map_err(|_| format!("invalid value '{value}' for {name}: expected a positive integer"))
            .and_then(|v| {
                if v == 0 {
                    Err(format!(
                        "invalid value '{value}' for {name}: must be greater than zero"
                    ))
                } else {
                    Ok(v)
                }
            }),
    }
}

pub(crate) fn positional(args: &[String], skip_flags_with_values: &[&str]) -> Option<String> {
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a.starts_with("--") {
            if skip_flags_with_values.contains(&a.as_str()) {
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        return Some(a.clone());
    }
    None
}
