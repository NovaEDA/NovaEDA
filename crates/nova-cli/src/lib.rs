//! The `nova` command line program.
//!
//! Each command is a module. It does its work through the Nova libraries and
//! returns an `Outcome`, which is printed here.

mod git;
mod new;

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use serde_json::Value;

/// Command line interface of Nova EDA.
#[derive(Debug, Parser)]
#[command(name = "nova", version)]
struct Cli {
    /// Run as if started in this folder.
    #[arg(short = 'C', value_name = "DIR", global = true)]
    directory: Option<PathBuf>,

    /// Print the result as JSON.
    #[arg(long, global = true)]
    json: bool,

    /// Leave out the closing line.
    #[arg(short, long, global = true, conflicts_with = "verbose")]
    quiet: bool,

    /// Print more.
    #[arg(short, long, global = true)]
    verbose: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Create a project in a new folder.
    New {
        /// Name of the project and of its folder.
        name: String,
        /// Do not set the folder up for git.
        #[arg(long)]
        no_git: bool,
    },

    /// Use git with a project.
    #[command(subcommand)]
    Git(GitCommand),
}

#[derive(Debug, Subcommand)]
enum GitCommand {
    /// Make a repository, `.gitignore` and `.gitattributes`.
    Init,
}

/// What a command did.
struct Outcome {
    /// The result, one line each.
    lines: Vec<String>,
    /// A closing line, left out with `--quiet`.
    summary: String,
    /// The same result for `--json`.
    json: Value,
    /// Whether problems were found, which gives exit code 1.
    found: bool,
}

/// Runs the command given on the command line.
///
/// The exit code is 0 if all is well, 1 if problems were found and 2 if the
/// command could not run.
pub fn run() -> ExitCode {
    let cli = Cli::parse();
    match execute(&cli) {
        Ok(outcome) => {
            // Nobody is left to tell if the output is closed early, as by
            // `head`.
            let _ = print(&cli, &outcome);
            ExitCode::from(u8::from(outcome.found))
        }
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(2)
        }
    }
}

fn execute(cli: &Cli) -> Result<Outcome, String> {
    if let Some(directory) = &cli.directory {
        std::env::set_current_dir(directory)
            .map_err(|error| format!("{}: {error}", directory.display()))?;
    }
    match &cli.command {
        Command::New { name, no_git } => new::run(name, !no_git, cli.verbose),
        Command::Git(GitCommand::Init) => git::init(cli.verbose),
    }
}

fn print(cli: &Cli, outcome: &Outcome) -> io::Result<()> {
    let mut out = io::stdout().lock();
    if cli.json {
        return writeln!(out, "{:#}", outcome.json);
    }
    for line in &outcome.lines {
        writeln!(out, "{line}")?;
    }
    if !cli.quiet && !outcome.summary.is_empty() {
        writeln!(out, "{}", outcome.summary)?;
    }
    Ok(())
}
