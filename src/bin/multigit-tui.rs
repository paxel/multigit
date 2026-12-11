//! multigit-tui: the terminal front end, as `multigit --tui`. On Windows it
//! is the console program, as `multigit.exe` is a window program there.

use multigit::start::{Front, Invocation, USAGE, main as start};
use std::process::ExitCode;

fn main() -> ExitCode {
    match Invocation::from_args(std::env::args()) {
        Invocation::Run(_) => start(Front::Terminal),
        Invocation::Version => {
            println!("{}", Invocation::version_line());
            ExitCode::SUCCESS
        }
        Invocation::Help => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Invocation::Unknown(arg) => {
            eprintln!("{}", Invocation::unknown_message(&arg));
            ExitCode::from(2)
        }
    }
}
