//! Command line tool: `cs2demo <command> <demo>`.

mod raw;

use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;

type AnyResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

#[derive(Parser)]
#[command(name = "cs2demo", about = "Parse and review Counter-Strike 2 demos")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Print the header and the players
    Info { demo: PathBuf },
    /// Print every game event as one JSON object per line
    Events {
        demo: PathBuf,
        /// Only events with this name. Can be used more than once
        #[arg(long)]
        name: Vec<String>,
    },
    /// Print entity fields of every player as one JSON object per line
    Props {
        demo: PathBuf,
        /// Only every Nth tick
        #[arg(long, default_value_t = 64)]
        every: i32,
        /// For example CCSPlayerPawn.m_iHealth or CCSPlayerController.m_iPing
        #[arg(required = true)]
        fields: Vec<String>,
    },
}

fn run(cli: Cli) -> AnyResult {
    match cli.command {
        Command::Info { demo } => raw::info(&demo),
        Command::Events { demo, name } => raw::events(&demo, &name),
        Command::Props { demo, every, fields } => raw::props(&demo, every, &fields),
    }
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if is_closed_pipe(&*e) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            let mut cause = e.source();
            while let Some(inner) = cause {
                eprintln!("  because: {inner}");
                cause = inner.source();
            }
            ExitCode::FAILURE
        }
    }
}

/// `cs2demo events x.dem | head` closes the output early. That is not an error.
fn is_closed_pipe(e: &(dyn std::error::Error + 'static)) -> bool {
    e.downcast_ref::<std::io::Error>().is_some_and(|e| e.kind() == std::io::ErrorKind::BrokenPipe)
}
