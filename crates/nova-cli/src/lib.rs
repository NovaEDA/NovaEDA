//! The `nova` command line program.
//!
//! Each command is a module. It does its work through the Nova libraries and
//! returns an `Outcome`, which is printed here.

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
mod pcb;
mod sch;

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use nova_core::Point;
use nova_core::units::format_mm;
use nova_parser::parser::project::open_project;
use serde_json::{Value, json};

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

    /// Make a project of a design of another program.
    ///
    /// Files of KiCad 6 and of EAGLE 6 and newer are read: `.kicad_pro`,
    /// `.kicad_sch`, `.kicad_pcb`, `.sch` and `.brd`. The schematic and the
    /// board are both taken over if they are beside each other. What Nova has
    /// no place for is left out and listed.
    Import {
        /// A file of the design, or a folder with one KiCad project.
        file: PathBuf,
        /// Name of the project and of its folder. Left out, it is that of the
        /// design.
        #[arg(long)]
        name: Option<String>,
        /// Do not set the folder up for git.
        #[arg(long)]
        no_git: bool,
    },

    /// Look for mistakes in files and in the design.
    Check {
        /// A project folder, or one file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Only check how the files are written.
        #[arg(long)]
        syntax: bool,
    },

    /// Check the electrical rules of the schematic.
    Erc {
        /// A project folder or project file.
        #[arg(default_value = ".")]
        path: PathBuf,
    },

    /// Show what a project holds.
    Info {
        /// A project folder or project file.
        #[arg(default_value = ".")]
        path: PathBuf,
    },

    /// Show what changed in the design.
    ///
    /// The files are compared with those of the last commit, or of the git
    /// revision OLD. With NEW, two revisions are compared. OLD and NEW can
    /// also be two schematic files or two board files.
    Diff {
        /// A git revision, such as `main` or `HEAD~1`, or a file.
        old: Option<String>,
        /// A git revision, or a file.
        new: Option<String>,
        /// A project folder or project file.
        #[arg(long, default_value = ".")]
        path: PathBuf,
    },

    /// Rewrite files in the form Nova writes them.
    Fmt {
        /// A folder, or one file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Only tell which files would change.
        #[arg(long)]
        check: bool,
    },

    /// Bring files of an older format up to date.
    ///
    /// There is only one format so far, so this only checks the files.
    Migrate {
        /// A folder, or one file.
        #[arg(default_value = ".")]
        path: PathBuf,
    },

    /// Use git with a project.
    #[command(subcommand)]
    Git(GitCommand),

    /// Work with the schematic of a project.
    #[command(subcommand)]
    Sch(SchCommand),

    /// Work with the board of a project.
    #[command(subcommand)]
    Pcb(PcbCommand),

    /// Make files from a design.
    #[command(subcommand)]
    Export(ExportCommand),

    /// Work with libraries of parts.
    ///
    /// Libraries are read from the library folders of a project, from every
    /// library file below another folder, or from one file.
    #[command(subcommand)]
    Lib(LibCommand),
}

#[derive(Debug, Subcommand)]
enum GitCommand {
    /// Make a repository, `.gitignore` and `.gitattributes`.
    Init,

    /// Let git merge designs and check files before a commit.
    ///
    /// This is for one copy of a repository. Everyone who works on the design
    /// runs it in theirs.
    Setup {
        /// Take it back.
        #[arg(long)]
        remove: bool,
    },

    /// Put the changes of two sides together, for git to run.
    ///
    /// The result is written to OURS. The exit code is 1 if there are
    /// conflicts.
    Merge {
        /// The file both sides started from.
        base: PathBuf,
        /// The file of this side.
        ours: PathBuf,
        /// The file of the other side.
        theirs: PathBuf,
        /// What the file is called in the repository. Left out, it is OURS.
        name: Option<PathBuf>,
    },

    /// What git runs at certain times.
    #[command(subcommand)]
    Hook(HookCommand),
}

#[derive(Debug, Subcommand)]
enum HookCommand {
    /// Check how the files that are about to be committed are written.
    PreCommit,
}

#[derive(Debug, Subcommand)]
enum SchCommand {
    /// List the symbols.
    List {
        /// A project folder or project file.
        #[arg(default_value = ".")]
        path: PathBuf,
    },

    /// List which pins are connected.
    Nets {
        /// A project folder or project file.
        #[arg(default_value = ".")]
        path: PathBuf,
    },

    /// Number the symbols that have no number yet, such as `R?`.
    Annotate {
        /// A project folder or project file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Number every symbol again.
        #[arg(long)]
        reset: bool,
    },
}

#[derive(Debug, Subcommand)]
enum PcbCommand {
    /// List the parts and tracks.
    List {
        /// A project folder or project file.
        #[arg(default_value = ".")]
        path: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
enum ExportCommand {
    /// The schematic as an SVG picture.
    Svg {
        /// A project folder or project file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// The file to write. It is printed if left out.
        #[arg(short, long, value_name = "FILE")]
        output: Option<PathBuf>,
    },

    /// The schematic on an A4 page, for printing.
    Pdf {
        /// A project folder or project file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// The file to write.
        #[arg(short, long, value_name = "FILE")]
        output: PathBuf,
    },

    /// What the schematic connects.
    Netlist {
        /// A project folder or project file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// The file to write. It is printed if left out.
        #[arg(short, long, value_name = "FILE")]
        output: Option<PathBuf>,
    },

    /// The bill of materials, as CSV.
    Bom {
        /// A project folder or project file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// The file to write. It is printed if left out.
        #[arg(short, long, value_name = "FILE")]
        output: Option<PathBuf>,
    },

    /// Where the parts are on the board, as CSV.
    ///
    /// The positions are those of the board file, where `y` grows downward.
    Pos {
        /// A project folder or project file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// The file to write. It is printed if left out.
        #[arg(short, long, value_name = "FILE")]
        output: Option<PathBuf>,
    },
}

#[derive(Debug, Subcommand)]
enum LibCommand {
    /// List the parts and footprints.
    List {
        /// A project, a folder of libraries or one library file.
        #[arg(default_value = ".")]
        path: PathBuf,
    },

    /// Find parts by name, group, description or tag.
    Search {
        query: String,
        /// A project, a folder of libraries or one library file.
        #[arg(default_value = ".")]
        path: PathBuf,
    },

    /// Show one part or footprint.
    Show {
        /// Such as `basic/Resistor/0603`.
        name: String,
        /// A project, a folder of libraries or one library file.
        #[arg(default_value = ".")]
        path: PathBuf,
    },

    /// Open the data sheet of a part.
    ///
    /// Web addresses, and pdf, png, jpg, txt and md files, are opened.
    Datasheet {
        /// Such as `basic/Resistor/0603`.
        name: String,
        /// A project, a folder of libraries or one library file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Only say where the data sheets are.
        #[arg(long)]
        print: bool,
    },

    /// Look for names used twice and pins that do not go with lands.
    Check {
        /// A project, a folder of libraries or one library file.
        #[arg(default_value = ".")]
        path: PathBuf,
    },

    /// Create a library file with one part to start from.
    New {
        kind: library::make::Kind,
        /// Name of the library and of its file.
        name: String,
    },

    /// Take over a symbol library of another program.
    ///
    /// KiCad `.kicad_sym` files are read.
    Import {
        /// A `.kicad_sym` file.
        file: PathBuf,
        /// The `.nva_sym` file to write.
        #[arg(short, long, value_name = "FILE")]
        output: PathBuf,
    },

    /// Put a symbol library and a footprint into a module file.
    ///
    /// The module is named after the footprint, and every symbol must name it.
    /// Modules already in the file are kept.
    Pack {
        /// A `.nva_sym` file.
        symbols: PathBuf,
        /// A `.nva_fp` file.
        footprint: PathBuf,
        /// The `.nva_mod` file.
        #[arg(short, long, value_name = "FILE")]
        output: PathBuf,
    },

    /// Write the modules of a file as separate libraries.
    Unpack {
        /// A `.nva_mod` file.
        file: PathBuf,
        /// The folder to write to.
        #[arg(short, long, value_name = "DIR")]
        output: PathBuf,
    },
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
        Command::Erc { path } => sch::erc(path),
        Command::Pcb(PcbCommand::List { path }) => pcb::list(path),
        Command::Export(ExportCommand::Svg { path, output }) => {
            export::svg(path, output.as_deref())
        }
        Command::Export(ExportCommand::Pdf { path, output }) => export::pdf(path, output),
        Command::Export(ExportCommand::Netlist { path, output }) => {
            export::netlist(path, output.as_deref())
        }
        Command::Export(ExportCommand::Bom { path, output }) => {
            export::bom(path, output.as_deref())
        }
        Command::Export(ExportCommand::Pos { path, output }) => {
            export::pos(path, output.as_deref())
        }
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

fn lib_command(command: &LibCommand) -> Result<Outcome, String> {
    use library::{datasheet, view};
    match command {
        LibCommand::List { path } => view::list(path),
        LibCommand::Search { query, path } => view::search(query, path),
        LibCommand::Show { name, path } => view::show(name, path),
        LibCommand::Datasheet { name, path, print } => datasheet::run(name, path, *print),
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

/// A line that says what its value is.
fn labeled(label: &str, value: &str) -> String {
    format!("{:<11}{value}", format!("{label}:"))
}

/// The project in a folder, or of a project file.
fn open(path: &Path) -> Result<nova_core::Project, String> {
    open_project(path)
        .map(|opened| opened.project)
        .map_err(|error| error.to_string())
}

/// A text for a column, which is never left empty.
fn cell(text: Option<&str>) -> String {
    text.filter(|text| !text.is_empty())
        .unwrap_or("-")
        .to_string()
}

fn point_text(point: Point) -> String {
    format!("{} {}", format_mm(point.x), format_mm(point.y))
}

/// A position as two lengths, written as in the files.
fn point_json(point: Point) -> Value {
    json!([format_mm(point.x), format_mm(point.y)])
}

/// Lines with their cells in columns, two spaces apart.
fn table(rows: &[Vec<String>]) -> Vec<String> {
    // Measured as printed, so that escapes do not move the columns.
    let rows: Vec<Vec<String>> = (rows.iter())
        .map(|row| row.iter().map(|cell| printable(cell)).collect())
        .collect();
    let mut widths = Vec::new();
    for row in &rows {
        widths.resize(widths.len().max(row.len()), 0);
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = cell.chars().count().max(*width);
        }
    }
    rows.iter()
        .map(|row| {
            let cells = row.iter().zip(&widths);
            let padded: Vec<_> = cells
                .map(|(cell, &width)| format!("{cell:width$}"))
                .collect();
            padded.join("  ").trim_end().to_string()
        })
        .collect()
}

/// A number with its noun, which takes an `s` unless there is one of it.
fn count(number: usize, noun: &str) -> String {
    let s = if number == 1 { "" } else { "s" };
    format!("{number} {noun}{s}")
}

/// Names and messages come from files and may hold control characters, which a
/// terminal would obey. They are shown as escapes instead.
fn printable(line: &str) -> String {
    let mut text = String::with_capacity(line.len());
    for character in line.chars() {
        if character.is_control() {
            text.extend(character.escape_default());
        } else {
            text.push(character);
        }
    }
    text
}

fn print(cli: &Cli, outcome: &Outcome) -> io::Result<()> {
    let mut out = io::stdout().lock();
    if cli.json {
        return writeln!(out, "{:#}", outcome.json);
    }
    for line in &outcome.lines {
        writeln!(out, "{}", printable(line))?;
    }
    if !cli.quiet && !outcome.summary.is_empty() {
        writeln!(out, "{}", printable(&outcome.summary))?;
    }
    Ok(())
}
