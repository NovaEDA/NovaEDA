//! What can be given on the command line.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};
use nova_layout::fab::Scale;

use crate::library;

/// Command line interface of Nova EDA.
#[derive(Debug, Parser)]
#[command(name = "nova", version)]
pub(crate) struct Cli {
    /// Run as if started in this folder.
    #[arg(short = 'C', value_name = "DIR", global = true)]
    pub(crate) directory: Option<PathBuf>,

    /// Print the result as JSON.
    #[arg(long, global = true)]
    pub(crate) json: bool,

    /// Leave out the closing line.
    #[arg(short, long, global = true, conflicts_with = "verbose")]
    pub(crate) quiet: bool,

    /// Print more.
    #[arg(short, long, global = true)]
    pub(crate) verbose: bool,

    #[command(subcommand)]
    pub(crate) command: Command,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Command {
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
    ///
    /// What the schematic says is fine as it is does not count, and is listed
    /// with `--verbose`.
    Erc {
        /// A project folder or project file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Leave out what is only a warning.
        #[arg(long)]
        errors: bool,
    },

    /// Check the design rules of the board.
    ///
    /// Its zones are filled first, as nothing else is made of them in the
    /// files. What the board says is fine as it is does not count, and is
    /// listed with `--verbose`.
    Drc {
        /// A project folder or project file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Leave out what is only a warning.
        #[arg(long)]
        errors: bool,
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

    /// Find out how the schematic works.
    ///
    /// The simulations are in the project file. What each part is follows from
    /// its value or from a model of its maker in a library folder of the
    /// project.
    ///
    /// This needs ngspice, a program of its own from
    /// <https://ngspice.sourceforge.io>. It is found where programs usually
    /// are, or where the variable NOVA_NGSPICE says.
    #[command(subcommand)]
    Sim(SimCommand),

    /// Make files from a design.
    #[command(subcommand)]
    Export(ExportCommand),

    /// Work with libraries of parts.
    ///
    /// Libraries are read from the library folders of a project, from every
    /// library file below another folder, or from one file. Folders inside
    /// folders are read too, to any depth.
    ///
    /// The standard library, from which every project can take parts, is the
    /// folder `library/std` that comes with the program, the one that the
    /// editor has loaded, or the one that the variable NOVA_LIBRARY names.
    #[command(subcommand)]
    Lib(LibCommand),
}

#[derive(Debug, Subcommand)]
pub(crate) enum GitCommand {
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
pub(crate) enum HookCommand {
    /// Check how the files that are about to be committed are written.
    PreCommit,
}

#[derive(Debug, Subcommand)]
pub(crate) enum SchCommand {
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
pub(crate) enum PcbCommand {
    /// List the parts and tracks.
    List {
        /// A project folder or project file.
        #[arg(default_value = ".")]
        path: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum SimCommand {
    /// List the simulations of a project.
    List {
        /// A project folder or project file.
        #[arg(default_value = ".")]
        path: PathBuf,
    },

    /// Work out one simulation, or all of them.
    ///
    /// The exit code is 1 if something in the design keeps one from being
    /// worked out.
    Run {
        /// A project folder or project file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// The simulation. All of them if left out.
        #[arg(long, value_name = "NAME")]
        name: Option<String>,
        /// The variant that is built. It is the design itself if left out.
        #[arg(long, value_name = "NAME")]
        variant: Option<String>,
        /// The file for all values of one simulation, as CSV.
        #[arg(short, long, value_name = "FILE")]
        output: Option<PathBuf>,
        /// How many seconds each may take.
        #[arg(long, value_name = "SECONDS", default_value_t = 60)]
        limit: u32,
    },

    /// Write what ngspice gets to work out.
    Netlist {
        /// A project folder or project file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// The simulation. It can be left out if there is only one.
        #[arg(long, value_name = "NAME")]
        name: Option<String>,
        /// The variant that is built. It is the design itself if left out.
        #[arg(long, value_name = "NAME")]
        variant: Option<String>,
        /// The file to write. It is printed if left out.
        #[arg(short, long, value_name = "FILE")]
        output: Option<PathBuf>,
    },

    /// List the models in the library folders of a project.
    ///
    /// The exit code is 1 if one of them cannot be used.
    Models {
        /// A project folder or project file.
        #[arg(default_value = ".")]
        path: PathBuf,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum ExportCommand {
    /// A sheet of the schematic as an SVG picture.
    Svg {
        /// A project folder or project file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// The name of the sheet. It is the first one if left out.
        #[arg(long, value_name = "NAME")]
        sheet: Option<String>,
        /// The variant that is built. It is the design itself if left out.
        #[arg(long, value_name = "NAME")]
        variant: Option<String>,
        /// The file to write. It is printed if left out.
        #[arg(short, long, value_name = "FILE")]
        output: Option<PathBuf>,
    },

    /// The schematic for printing, each sheet on an A4 page.
    Pdf {
        /// A project folder or project file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// The variant that is built. It is the design itself if left out.
        #[arg(long, value_name = "NAME")]
        variant: Option<String>,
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
    ///
    /// Its columns and lines are those that the design has for it. A column
    /// shows References, Quantity, Value, Footprint, Symbol or a property of the
    /// parts, such as Manufacturer. With `--json` all that is known is told.
    Bom {
        /// A project folder or project file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// The variant that is built. It is the design itself if left out.
        #[arg(long, value_name = "NAME")]
        variant: Option<String>,
        /// The columns, as in `Quantity,Value,"Part number=MPN"`: what each shows,
        /// and after `=` what is written above it.
        #[arg(long, value_name = "NAMES", value_delimiter = ',')]
        columns: Option<Vec<String>>,
        /// What the parts in a line have in common, as in `Value,Footprint`. With
        /// `""` each part has a line of its own.
        #[arg(long, value_name = "NAMES", value_delimiter = ',')]
        group_by: Option<Vec<String>>,
        /// The file to write. It is printed if left out.
        #[arg(short, long, value_name = "FILE")]
        output: Option<PathBuf>,
    },

    /// Where the parts are on the board, as CSV.
    ///
    /// The positions fit the Gerber files, where `y` grows upward.
    Pos {
        /// A project folder or project file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// The variant that is built. It is the design itself if left out.
        #[arg(long, value_name = "NAME")]
        variant: Option<String>,
        /// The file to write. It is printed if left out.
        #[arg(short, long, value_name = "FILE")]
        output: Option<PathBuf>,
    },

    /// The board as a drawing for people, as an SVG picture or a PDF document.
    ///
    /// A document has a page for each layer, with the outline on all of them.
    /// A picture has them all, each in a group with its name.
    Board(BoardExport),

    /// The board with its parts as a solid body, for programs that design
    /// housings, as a STEP file.
    ///
    /// The back of the board is at `z` 0. Parts have the models that their
    /// footprints are linked to, if those are STEP files too. Vias have no hole
    /// in it.
    Step(StepExport),

    /// The layers of the board as Gerber files.
    ///
    /// The exit code is 1 if the board has errors against its rules. The files
    /// are written all the same.
    Gerber {
        /// A project folder or project file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// The folder for the files. It is made if it is not there.
        #[arg(short, long, value_name = "FOLDER")]
        output: PathBuf,
    },

    /// The holes of the board as Excellon files.
    ///
    /// The exit code is 1 if the board has errors against its rules. The files
    /// are written all the same.
    Drill {
        /// A project folder or project file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// The folder for the files. It is made if it is not there.
        #[arg(short, long, value_name = "FOLDER")]
        output: PathBuf,
    },

    /// All that a factory needs in one ZIP file: the layers, the holes, the
    /// bill of materials and where the parts are.
    ///
    /// The exit code is 1 if the board has errors against its rules. The file
    /// is written all the same.
    Fab {
        /// A project folder or project file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// The variant that is built. It is the design itself if left out.
        #[arg(long, value_name = "NAME")]
        variant: Option<String>,
        /// The file to write.
        #[arg(short, long, value_name = "FILE")]
        output: PathBuf,
    },

    /// All of the board in one file of the format IPC-2581, with its layers,
    /// holes, parts and nets.
    ///
    /// The exit code is 1 if the board has errors against its rules. The file
    /// is written all the same.
    Ipc2581 {
        /// A project folder or project file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// The variant that is built. It is the design itself if left out.
        #[arg(long, value_name = "NAME")]
        variant: Option<String>,
        /// The file to write, such as `board.xml`.
        #[arg(short, long, value_name = "FILE")]
        output: PathBuf,
    },

    /// All of the board as a folder of the format ODB++, packed into one file.
    ///
    /// The exit code is 1 if the board has errors against its rules. The file
    /// is written all the same.
    Odb {
        /// A project folder or project file.
        #[arg(default_value = ".")]
        path: PathBuf,
        /// The variant that is built. It is the design itself if left out.
        #[arg(long, value_name = "NAME")]
        variant: Option<String>,
        /// The file to write, such as `board.tgz`.
        #[arg(short, long, value_name = "FILE")]
        output: PathBuf,
    },
}

#[derive(Debug, Args)]
pub(crate) struct BoardExport {
    /// A project folder or project file.
    #[arg(default_value = ".")]
    pub(crate) path: PathBuf,
    /// The file to write, whose name ends with `.svg` or `.pdf`.
    #[arg(short, long, value_name = "FILE")]
    pub(crate) output: PathBuf,
    /// What is shown, such as `copper-top,print-top,outline`. It is all that
    /// has something in it if left out.
    #[arg(long, value_name = "NAMES", value_delimiter = ',')]
    pub(crate) layers: Option<Vec<String>>,
    /// All layers on one page, like films on each other.
    #[arg(long)]
    pub(crate) together: bool,
    /// What is seen from the back, so that the print there can be read.
    #[arg(long, value_enum, value_name = "WHICH", default_value = "none")]
    pub(crate) mirror: Mirrored,
    /// All in black.
    #[arg(long)]
    pub(crate) black: bool,
    /// How many times as large as it is the board is in a document, or `fit`
    /// for as large as an A4 page has room for. It has its true size if left
    /// out.
    #[arg(long, value_name = "NUMBER", value_parser = read_scale)]
    pub(crate) scale: Option<Scale>,
}

#[derive(Debug, Args)]
pub(crate) struct StepExport {
    /// A project folder or project file.
    #[arg(default_value = ".")]
    pub(crate) path: PathBuf,
    /// The variant that is built. It is the design itself if left out.
    #[arg(long, value_name = "NAME")]
    pub(crate) variant: Option<String>,
    /// Put the middle of the board at the origin. Else it is where the design
    /// has it, and stays there if its outline changes.
    #[arg(long)]
    pub(crate) centered: bool,
    /// Put boxes where parts have no model. How high they are is a guess.
    #[arg(long)]
    pub(crate) boxes: bool,
    /// The file to write, such as `board.step`.
    #[arg(short, long, value_name = "FILE")]
    pub(crate) output: PathBuf,
}

/// Which layers are seen from the back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum Mirrored {
    /// None of them.
    None,
    /// Those of the back.
    Back,
    /// All of them.
    All,
}

fn read_scale(text: &str) -> Result<Scale, String> {
    if text.eq_ignore_ascii_case("fit") {
        return Ok(Scale::Fit);
    }
    let times = text.parse().ok();
    let times = times.filter(|times| (0.01..=100.0).contains(times));
    let times = times.ok_or("it has to be a number from 0.01 to 100, or `fit`")?;
    Ok(Scale::Times(times))
}

#[derive(Debug, Subcommand)]
pub(crate) enum LibCommand {
    /// List the parts and footprints.
    List {
        /// A project, a folder of libraries or one library file.
        #[arg(default_value = ".")]
        path: PathBuf,
    },

    /// Find parts by name, group, description or tag.
    Search {
        query: String,
        /// A project, a folder of libraries or one library file. Without it,
        /// the current folder and the standard library.
        path: Option<PathBuf>,
    },

    /// Show one part or footprint.
    Show {
        /// Such as `basic/Resistor/0603`.
        name: String,
        /// A project, a folder of libraries or one library file. Without it,
        /// the current folder and the standard library.
        path: Option<PathBuf>,
    },

    /// Open the data sheet of a part.
    ///
    /// Web addresses, and pdf, png, jpg, txt and md files, are opened.
    Datasheet {
        /// Such as `basic/Resistor/0603`.
        name: String,
        /// A project, a folder of libraries or one library file. Without it,
        /// the current folder and the standard library.
        path: Option<PathBuf>,
        /// Only say where the data sheets are.
        #[arg(long)]
        print: bool,
    },

    /// Link footprints to the 3D models of their parts, or show the links.
    ///
    /// A model with the name of the footprint or of its file, such as
    /// `r_0603.step` beside `r_0603.nva_mod`, is used without a link.
    ///
    /// STEP, STL and VRML files can be linked. The path is kept relative to the
    /// library file, so both have to be moved together.
    ///
    /// The exit code is 1 if a model that is shown is not there.
    Model {
        /// A `.nva_mod` or `.nva_fp` file.
        file: PathBuf,
        /// The model to link, such as `r_0603.step`.
        #[arg(conflicts_with = "remove")]
        model: Option<PathBuf>,
        /// The footprint or module, if the file has several.
        #[arg(long, value_name = "NAME")]
        name: Option<String>,
        /// Take the link away. The model itself is kept.
        #[arg(long)]
        remove: bool,
    },

    /// Copy parts of the standard library into the project.
    ///
    /// A symbol comes with its footprint. Without names, whatever the design
    /// names and the project does not have is copied.
    Add {
        /// Such as `Device/R`, `R_0603/Resistor/0603` or `R_0603`.
        names: Vec<String>,
    },

    /// Look for names used twice and pins that do not go with lands.
    Check {
        /// A project, a folder of libraries or one library file.
        #[arg(default_value = ".")]
        path: PathBuf,
    },

    /// Create a library file with one part to start from.
    ///
    /// A footprint with the name of one that comes with the program, such as
    /// `SOIC-8` or `Header_1x04`, is that one.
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
