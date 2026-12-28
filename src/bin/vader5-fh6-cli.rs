//! Console companion binary: `vader5-fh6-cli [--test] [--dump-udp] [--mock-fh6] [--help]`.
//! Normal mode (no flags) listens for FH6 UDP telemetry and drives the controller
//! with the same shared library used by the GUI.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    vader5_fh6_haptics::cli::main_entry(args)
}
