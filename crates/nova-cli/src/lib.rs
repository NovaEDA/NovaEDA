//! The `nova` command line program.
//!
//! Each command is a module. It does its work through the Nova libraries and
//! returns an `Outcome`, which is printed here.

mod args;
mod check;
mod diff;
mod export;
mod fmt;
mod git;
mod import;
mod info;
mod library;
mod migrate;
mod new;
mod output;
mod pcb;
mod review;
mod sch;
mod sim;

use std::path::Path;
use std::process::ExitCode;

use clap::Parser;
use nova_parser::parser::project::open_project;

use args::{
    Cli, Command, ExportCommand, GitCommand, HookCommand, LibCommand, PcbCommand, SchCommand,
    SimCommand,
};
use output::{Outcome, cell, count, labeled, point_json, point_text, print, printable, table};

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
            // An error may list several problems, one to a line.
            let lines: Vec<_> = message.split('\n').map(printable).collect();
            eprintln!("error: {}", lines.join("\n"));
            ExitCode::from(2)
        }
    }
}

fn execute(cli: &Cli) -> Result<Outcome, String> {
    if let Some(directory) = &cli.directory {
        std::env::set_current_dir(directory)
            .map_err(|error| format!("{}: {error}", directory.display()))?;
    }
    let told = |only_errors| review::Told {
        only_errors,
        verbose: cli.verbose,
    };
    match &cli.command {
        Command::New { name, no_git } => new::run(name, !no_git, cli.verbose),
        Command::Import { file, name, no_git } => import::run(file, name.as_deref(), !no_git),
        Command::Check { path, syntax } => check::run(path, *syntax, cli.verbose),
        Command::Info { path } => info::run(path, cli.verbose),
        Command::Fmt { path, check } => fmt::run(path, *check),
        Command::Migrate { path } => migrate::run(path),
        Command::Diff { old, new, path } => diff::run(old.as_deref(), new.as_deref(), path),
        Command::Git(command) => git_command(command, cli.verbose),
        Command::Sch(SchCommand::List { path }) => sch::list(path),
        Command::Sch(SchCommand::Nets { path }) => sch::nets(path),
        Command::Sch(SchCommand::Annotate { path, reset }) => sch::annotate(path, *reset),
        Command::Erc { path, errors } => sch::erc(path, told(*errors)),
        Command::Drc { path, errors } => pcb::drc(path, told(*errors)),
        Command::Pcb(PcbCommand::List { path }) => pcb::list(path),
        Command::Sim(command) => sim_command(command),
        Command::Export(ExportCommand::Svg {
            path,
            sheet,
            variant,
            output,
        }) => export::svg(
            path,
            sheet.as_deref(),
            variant.as_deref(),
            output.as_deref(),
        ),
        Command::Export(ExportCommand::Pdf {
            path,
            variant,
            output,
        }) => export::pdf(path, variant.as_deref(), output),
        Command::Export(ExportCommand::Netlist { path, output }) => {
            export::netlist(path, output.as_deref())
        }
        Command::Export(ExportCommand::Bom {
            path,
            variant,
            columns,
            group_by,
            output,
        }) => export::bom(
            path,
            variant.as_deref(),
            (columns.as_deref(), group_by.as_deref()),
            output.as_deref(),
        ),
        Command::Export(ExportCommand::Pos {
            path,
            variant,
            output,
        }) => export::pos(path, variant.as_deref(), output.as_deref()),
        Command::Export(ExportCommand::Board(asked)) => export::board(asked),
        Command::Export(ExportCommand::Step(asked)) => export::step(asked),
        Command::Export(ExportCommand::Gerber { path, output }) => export::gerber(path, output),
        Command::Export(ExportCommand::Drill { path, output }) => export::drill(path, output),
        Command::Export(ExportCommand::Fab {
            path,
            variant,
            output,
        }) => export::fab(path, variant.as_deref(), output),
        Command::Export(ExportCommand::Ipc2581 {
            path,
            variant,
            output,
        }) => export::ipc2581(path, variant.as_deref(), output),
        Command::Export(ExportCommand::Odb {
            path,
            variant,
            output,
        }) => export::odb(path, variant.as_deref(), output),
        Command::Lib(command) => lib_command(command),
    }
}

fn git_command(command: &GitCommand, verbose: bool) -> Result<Outcome, String> {
    match command {
        GitCommand::Init => git::init(verbose),
        GitCommand::Setup { remove: false } => git::setup::install(),
        GitCommand::Setup { remove: true } => git::setup::remove(),
        GitCommand::Merge {
            base,
            ours,
            theirs,
            name,
        } => git::merge::run(base, ours, theirs, name.as_deref().unwrap_or(ours)),
        GitCommand::Hook(HookCommand::PreCommit) => git::hook::pre_commit(),
    }
}

fn sim_command(command: &SimCommand) -> Result<Outcome, String> {
    match command {
        SimCommand::List { path } => sim::list(path),
        SimCommand::Models { path } => sim::models(path),
        SimCommand::Run {
            path,
            name,
            variant,
            output,
            limit,
        } => sim::run(
            path,
            name.as_deref(),
            variant.as_deref(),
            output.as_deref(),
            *limit,
        ),
        SimCommand::Netlist {
            path,
            name,
            variant,
            output,
        } => sim::netlist(path, name.as_deref(), variant.as_deref(), output.as_deref()),
    }
}

fn lib_command(command: &LibCommand) -> Result<Outcome, String> {
    use library::{datasheet, view};
    match command {
        LibCommand::List { path } => view::list(path),
        LibCommand::Search { query, path } => view::search(query, path.as_deref()),
        LibCommand::Show { name, path } => view::show(name, path.as_deref()),
        LibCommand::Datasheet { name, path, print } => {
            datasheet::run(name, path.as_deref(), *print)
        }
        LibCommand::Model {
            file,
            model,
            name,
            remove,
        } => match (model, remove) {
            (None, false) => library::model::show(file, name.as_deref()),
            (model, _) => library::model::link(file, name.as_deref(), model.as_deref()),
        },
        LibCommand::Add { names } => library::add::run(names),
        LibCommand::Check { path } => library::check::run(path),
        LibCommand::New { kind, name } => library::make::run(*kind, name),
        LibCommand::Import { file, output } => library::import::run(file, output),
        LibCommand::Pack {
            symbols,
            footprint,
            output,
        } => library::pack::pack(symbols, footprint, output),
        LibCommand::Unpack { file, output } => library::pack::unpack(file, output),
    }
}

/// The project in a folder, or of a project file.
fn open(path: &Path) -> Result<nova_core::Project, String> {
    open_project(path)
        .map(|opened| opened.project)
        .map_err(|error| error.to_string())
}
