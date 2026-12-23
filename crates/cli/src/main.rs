//! Command line tool: `cs2demo <command> <demo>`.

mod files;
mod matches;
mod raw;
mod report;
mod review;
mod stats;
mod usage;

use clap::{Parser, Subcommand, ValueEnum};
use demo_analysis::heatmap::What;
use demo_analysis::model::Side;
use std::path::PathBuf;
use std::process::ExitCode;

type AnyResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

#[derive(Parser)]
#[command(name = "cs2demo", version, about = "Parse and review Counter-Strike 2 demos")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Clone, Copy, ValueEnum)]
enum SideArg {
    T,
    Ct,
}

#[derive(Clone, Copy, ValueEnum)]
enum WhatArg {
    Time,
    Kills,
    Deaths,
    Utility,
}

impl From<WhatArg> for What {
    fn from(what: WhatArg) -> What {
        match what {
            WhatArg::Time => What::Time,
            WhatArg::Kills => What::Kills,
            WhatArg::Deaths => What::Deaths,
            WhatArg::Utility => What::Utility,
        }
    }
}

impl From<SideArg> for Side {
    fn from(side: SideArg) -> Side {
        match side {
            SideArg::T => Side::T,
            SideArg::Ct => Side::Ct,
        }
    }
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
    /// Print the match as JSON: players, rounds, economy, kills, damage, shots, grenades
    Match {
        demo: PathBuf,
        /// Only things that this player (name or Steam ID) was part of
        #[arg(long)]
        player: Option<String>,
    },
    /// Kills, ADR, KAST, opening duels, trades and clutches
    Stats {
        #[arg(required = true)]
        demos: Vec<PathBuf>,
        #[arg(long)]
        player: Option<String>,
        /// Only rounds on this side
        #[arg(long)]
        side: Option<SideArg>,
        #[arg(long)]
        json: bool,
    },
    /// Review the deaths of one player and rank the mistakes over all demos
    Review {
        #[arg(required = true)]
        demos: Vec<PathBuf>,
        #[arg(long, default_value = "zvezda")]
        player: String,
        #[arg(long)]
        json: bool,
        /// Also show deaths without a flag
        #[arg(long)]
        all: bool,
        /// Review every player of the demos and print that as JSON
        #[arg(long, conflicts_with_all = ["player", "all"])]
        everyone: bool,
    },
    /// How a player uses utility and where they stand, next to everyone else
    Usage {
        #[arg(required = true)]
        demos: Vec<PathBuf>,
        #[arg(long, default_value = "zvezda")]
        player: String,
        #[arg(long)]
        side: Option<SideArg>,
        #[arg(long)]
        json: bool,
    },
    /// Draw where something happened, one picture per map
    Heatmap {
        #[arg(required = true)]
        demos: Vec<PathBuf>,
        #[arg(long, default_value = "zvezda")]
        player: String,
        #[arg(long, default_value = "deaths")]
        what: WhatArg,
        #[arg(long)]
        side: Option<SideArg>,
        /// Folder for the pictures
        #[arg(long, default_value = "out")]
        out: PathBuf,
        /// Write the numbers as JSON instead of a picture
        #[arg(long)]
        json: bool,
    },
    /// Write one match with my review as a web page
    Report {
        demo: PathBuf,
        #[arg(long, default_value = "zvezda")]
        player: String,
        /// The file to write. Without this it goes to out/<name of the demo>.html
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Write a match without names and Steam IDs as the sample of the web page
    Sample {
        demo: PathBuf,
        #[arg(long, default_value = "zvezda")]
        player: String,
        #[arg(long, default_value = "web/sample")]
        out: PathBuf,
    },
    /// Print the record of every tick as CSV: position, angles, velocity, health, money...
    Ticks {
        demo: PathBuf,
        #[arg(long)]
        player: Option<String>,
        /// Only every Nth tick
        #[arg(long, default_value_t = 1)]
        every: i32,
    },
}

fn run(cli: Cli) -> AnyResult {
    match cli.command {
        Command::Info { demo } => raw::info(&demo),
        Command::Events { demo, name } => raw::events(&demo, &name),
        Command::Props { demo, every, fields } => raw::props(&demo, every, &fields),
        Command::Match { demo, player } => matches::print_match(&demo, player.as_deref()),
        Command::Stats { demos, player, side, json } => {
            stats::run(&demos, player.as_deref(), side.map(Side::from), json)
        }
        Command::Review { demos, everyone: true, .. } => review::run_everyone(&demos),
        Command::Review { demos, player, json, all, .. } => review::run(&demos, &player, json, all),
        Command::Usage { demos, player, side, json } => {
            usage::run(&demos, &player, side.map(Side::from), json)
        }
        Command::Heatmap { demos, player, what, side, out, json } => {
            usage::heatmaps(&demos, &player, what.into(), side.map(Side::from), &out, json)
        }
        Command::Report { demo, player, out } => report::run(&demo, &player, out),
        Command::Sample { demo, player, out } => report::sample(&demo, &player, &out),
        Command::Ticks { demo, player, every } => {
            matches::print_ticks(&demo, player.as_deref(), every)
        }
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
