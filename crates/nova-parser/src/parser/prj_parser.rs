use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};
use toml_edit::{DocumentMut, Item, TableLike};
use uuid::Uuid;

use crate::utils::fs::{write_new, write_replacing};
use crate::utils::path::{is_inside_folder, is_valid_file_name};

/// The contents of a Nova project file (`.nva_prj`).
///
/// A `ProjectManifest` describes one project: its [metadata], its
/// [settings], and where its [documents] and [libraries] are. The schematic
/// and PCB data themselves live in separate files.
///
/// It is created by deserializing a TOML document. The [`dependencies`],
/// [`plugins`] and [`extensions`] tables may be omitted, in which case they
/// are empty. All other fields are required.
///
/// Paths are stored as written. Deserializing does not check that they
/// exist, are relative, or stay inside the project folder.
///
/// [metadata]: ProjectMetadata
/// [settings]: ProjectSettings
/// [documents]: ProjectDocuments
/// [libraries]: ProjectLibraries
/// [`dependencies`]: ProjectManifest::dependencies
/// [`plugins`]: ProjectManifest::plugins
/// [`extensions`]: ProjectManifest::extensions
///
/// # Errors
///
/// Deserializing returns an error if a required field or table is missing, or
/// if a value has the wrong type or is not a valid version or UUID.
///
/// Unknown keys are ignored. Deserializing also accepts a `format_version`
/// this program does not support; [`validate_prj`] rejects it.
///
/// # Examples
///
/// Basic usage:
///
/// ```
/// use nova_parser::parser::prj_parser::ProjectManifest;
///
/// let manifest: ProjectManifest = toml::from_str(
///     r#"
///     format_version = "1.0.0"
///
///     [project]
///     id = "550e8400-e29b-41d4-a716-446655440000"
///     name = "demo"
///     version = "0.1.0"
///     license = "CERN-OHL-S-2.0"
///
///     [settings]
///     coordinate_resolution = "1nm"
///     language = "en-US"
///
///     [documents]
///     main-schematic = "./demo-sch.nva_sch"
///     board = "./demo-pcb.nva_pcb"
///
///     [libraries]
///     symbols = ["libraries/"]
///     "#,
/// )?;
///
/// assert_eq!(manifest.project.name, "demo");
/// assert!(manifest.dependencies.is_empty());
/// # Ok::<(), toml::de::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectManifest {
    /// The version of the file format, not of the project.
    pub format_version: Version,

    /// Identity and descriptive information about the project.
    pub project: ProjectMetadata,
    /// Settings such as the display unit and language.
    pub settings: ProjectSettings,
    /// The schematic and board files that belong to the project.
    pub documents: ProjectDocuments,
    /// The folders searched for symbols, footprints and 3D models.
    pub libraries: ProjectLibraries,

    /// The versions of the design that are built with other parts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<ProjectVariant>,

    /// The simulations of the design.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub simulations: Vec<ProjectSimulation>,

    /// How the bill of materials is laid out. The usual way if omitted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bom: Option<ProjectBom>,

    /// What is written in the title block of the sheets.
    #[serde(default, skip_serializing_if = "ProjectHeading::is_empty")]
    pub heading: ProjectHeading,

    /// External libraries the project needs, keyed by name.
    #[serde(default)]
    pub dependencies: BTreeMap<String, Dependency>,

    /// Plugin configurations, keyed by plugin name.
    #[serde(default)]
    pub plugins: BTreeMap<String, PluginConfig>,

    /// Arbitrary data stored by plugins or other tools.
    #[serde(default)]
    pub extensions: BTreeMap<String, toml::Value>,
}

/// The `[project]` table: what the project is and who made it.
///
/// # Errors
///
/// Deserializing returns an error if `id`, `name`, `version` or `license` is
/// missing, if `id` is not a UUID, or if `version` is not a semantic version
/// such as `0.1.0`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectMetadata {
    /// Unique identifier of the project. Written as `id` in the file.
    #[serde(rename = "id")]
    pub project_id: Uuid,

    /// Name of the project.
    pub name: String,
    /// Version of the user's design.
    pub version: Version,

    /// Short description. Empty if omitted.
    #[serde(default)]
    pub description: String,

    /// People who made the project. Empty if omitted.
    #[serde(default)]
    pub authors: Vec<String>,

    /// Terms under which others may use the design. Not validated.
    pub license: String,
}

/// The `[settings]` table: how the project is shown and stored.
///
/// # Errors
///
/// Deserializing returns an error if `coordinate_resolution` or `language` is
/// missing, or if `unit` or `coordinate_resolution` has an unsupported value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectSettings {
    /// Length unit used for display and input. Millimeters if omitted.
    #[serde(default)]
    pub unit: LengthUnit,

    /// The smallest step in which coordinates are stored.
    pub coordinate_resolution: CoordinateResolution,

    /// Language tag such as `en-US`. Not validated.
    pub language: String,
}

/// A length unit for display and input.
///
/// It does not change how coordinates are stored.
///
/// # Errors
///
/// Deserializing returns an error for any value other than `"mm"`, `"mil"` or
/// `"inch"`. The values are case-sensitive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LengthUnit {
    /// Millimeters. This is the default.
    #[default]
    Mm,
    /// Thousandths of an inch (0.0254 mm).
    Mil,
    /// Inches (25.4 mm).
    Inch,
}

/// The smallest step in which coordinates are stored.
///
/// # Errors
///
/// Deserializing returns an error for any value other than `"1nm"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CoordinateResolution {
    /// One nanometer. Written as `"1nm"`.
    #[default]
    #[serde(rename = "1nm")]
    Nanometer,
}

/// The `[documents]` table: the design files that belong to the project.
///
/// # Errors
///
/// Deserializing returns an error if `main-schematic` or `board` is missing.
/// It does not check that the files exist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectDocuments {
    /// The schematic opened first. Written as `main-schematic` in the file.
    #[serde(rename = "main-schematic")]
    pub main_schematic: PathBuf,

    /// Additional schematic sheets. Empty if omitted.
    #[serde(default)]
    pub schematics: Vec<PathBuf>,

    /// The PCB design file.
    pub board: PathBuf,
}

/// The `[libraries]` table: folders searched for parts.
///
/// Every key may be omitted and is then an empty list.
///
/// # Errors
///
/// Deserializing returns an error if a value is not a list of paths.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectLibraries {
    /// Folders that contain symbol libraries.
    pub symbols: Vec<PathBuf>,
    /// Folders that contain footprints.
    pub footprints: Vec<PathBuf>,
    /// Folders that contain 3D models.
    pub models: Vec<PathBuf>,
}

/// One of the `[[variants]]`: a version of the design in which some parts are
/// others or left out. Which ones they are is in the schematic.
///
/// # Errors
///
/// Deserializing returns an error if `name` is missing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectVariant {
    /// What it is called, such as `Lite`.
    pub name: String,
    /// What it is for. Empty if omitted.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
}

/// The `[bom]` table: how the bill of materials is laid out.
///
/// ```toml
/// [bom]
/// columns = ["References", "Quantity", { name = "Part number", title = "MPN" }]
/// group_by = ["Value", "Footprint"]
/// ```
///
/// # Errors
///
/// Deserializing returns an error if `columns` or `group_by` is missing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectBom {
    /// The columns from left to right.
    pub columns: Vec<ProjectBomColumn>,
    /// The columns in which all parts of a line are the same. If there is none,
    /// each part has a line of its own.
    pub group_by: Vec<String>,
}

/// The `[heading]` table: what is written in the title block of the sheets.
///
/// ```toml
/// [heading]
/// title = "Motor driver"
/// company = "Acme"
/// revision = "B"
/// date = "2026-12-27"
/// notes = ["For the test only"]
/// ```
///
/// # Errors
///
/// Deserializing returns an error if something else than `notes` is no text, or
/// if `notes` is no list of texts.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectHeading {
    /// The title. The name of the project if omitted.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// Who made the design.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub company: String,
    /// Which state of the design it is.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub revision: String,
    /// When that was made.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub date: String,
    /// More lines.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
}

impl ProjectHeading {
    /// Whether nothing is said.
    pub fn is_empty(&self) -> bool {
        *self == ProjectHeading::default()
    }
}

/// One of the `columns` of a [`ProjectBom`]: `References`, `Quantity`, `Value`,
/// `Footprint`, `Symbol` or the name of a field of the parts.
///
/// # Errors
///
/// Deserializing returns an error for anything but a text or a table with a
/// `name` and a `title`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ProjectBomColumn {
    /// A column with its name above it.
    Named(String),
    /// A column with something else above it.
    Titled {
        /// What it shows.
        name: String,
        /// What is above it.
        title: String,
    },
}

impl ProjectBomColumn {
    /// What the column shows.
    pub fn name(&self) -> &String {
        match self {
            ProjectBomColumn::Named(name) | ProjectBomColumn::Titled { name, .. } => name,
        }
    }
}

/// One of the `[[simulations]]`: what is worked out about the design. What a
/// single part is in a simulation is in the schematic and the libraries.
///
/// Numbers are texts, such as `"5ms"`, and are not validated.
///
/// # Errors
///
/// Deserializing returns an error if `name`, `analysis` or what the analysis
/// needs is missing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectSimulation {
    /// What it is called, such as `Step`.
    pub name: String,
    /// What is worked out, and over what.
    #[serde(flatten)]
    pub analysis: ProjectAnalysis,
    /// The net that has 0 V. The one with a ground label if omitted.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ground: String,
    /// What is looked at, such as `V(OUT)`. All nets with a label if omitted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub probes: Vec<String>,
    /// What feeds the design.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<ProjectSource>,
}

/// The `analysis` of a [`ProjectSimulation`], with the keys that go with it.
///
/// # Errors
///
/// Deserializing returns an error for any other `analysis`, or if one of the
/// keys is missing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "analysis", rename_all = "lowercase")]
pub enum ProjectAnalysis {
    /// What everything settles at.
    Point,
    /// The same for each step of a source.
    Sweep {
        /// The source that is stepped.
        source: String,
        /// Its first value.
        from: String,
        /// Its last value.
        to: String,
        /// How far one value is from the next.
        step: String,
    },
    /// How small signals of many frequencies come through.
    Frequency {
        /// The lowest frequency.
        from: String,
        /// The highest frequency.
        to: String,
        /// How many frequencies there are in a decade.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        points: String,
    },
    /// What happens over time.
    Time {
        /// When it ends.
        stop: String,
        /// The longest step.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        step: String,
    },
}

/// One of the `[[simulations.sources]]`: something that is connected to two
/// nets for a simulation.
///
/// # Errors
///
/// Deserializing returns an error if `name`, `plus` or `drive` is missing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectSource {
    /// What it is called, such as `VIN`.
    pub name: String,
    /// What it gives. A voltage if omitted.
    #[serde(default, skip_serializing_if = "SourceKind::is_voltage")]
    pub kind: SourceKind,
    /// The net at its positive end.
    pub plus: String,
    /// The net at its other end. The ground if omitted.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub minus: String,
    /// What it gives, such as `SIN(0 1 1k)`. Not validated.
    pub drive: String,
}

/// What a [`ProjectSource`] gives.
///
/// # Errors
///
/// Deserializing returns an error for any value other than `"voltage"` or
/// `"current"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    /// A voltage. This is the default.
    #[default]
    Voltage,
    /// A current.
    Current,
}

impl SourceKind {
    fn is_voltage(&self) -> bool {
        *self == SourceKind::Voltage
    }
}

/// One entry of the `[dependencies]` table.
///
/// It is written either as a version requirement string or as a table.
///
/// # Errors
///
/// Deserializing returns an error if the value is a string that is not a valid
/// version requirement, or a table that is not valid [`DependencyDetail`].
/// The message does not say which of the two forms failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Dependency {
    /// A version requirement. `"1.0.0"` means `^1.0.0`.
    Version(VersionReq),
    /// A table that says where and which version to get.
    Detailed(DependencyDetail),
}

/// The table form of a [`Dependency`].
///
/// Every key is optional. Combinations are not checked: an empty table, or one
/// with both `path` and `git`, is accepted.
///
/// # Errors
///
/// Deserializing returns an error if the table has an unknown key or if
/// `version` is not a valid version requirement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DependencyDetail {
    /// Acceptable versions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<VersionReq>,

    /// Local folder of the dependency.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<PathBuf>,

    /// URL of a Git repository.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub git: Option<String>,

    /// Git branch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,

    /// Git tag.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,

    /// Git commit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rev: Option<String>,
}

/// One entry of the `[plugins]` table.
///
/// # Errors
///
/// Deserializing returns an error if `enabled` is missing or if `version` is
/// not a valid version requirement.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginConfig {
    /// Acceptable plugin versions. Any version if omitted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<VersionReq>,

    /// Whether the plugin is turned on.
    pub enabled: bool,

    /// Settings passed to the plugin. Empty if omitted.
    #[serde(default)]
    pub settings: BTreeMap<String, toml::Value>,
}

/// The errors that can occur while working with a project.
#[derive(Debug, thiserror::Error)]
pub enum ProjectError {
    /// Reading or writing a file failed.
    #[error("Project I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// The project file is not valid TOML or does not match the manifest.
    #[error("Failed to parse project manifest: {0}")]
    Parse(#[from] toml::de::Error),

    /// The manifest could not be written as TOML.
    #[error("Failed to serialize project manifest: {0}")]
    Serialize(#[from] toml::ser::Error),

    /// The file format version is not supported.
    #[error("Unsupported project format version: {0}")]
    UnsupportedVersion(Version),

    /// The file was parsed, but its contents are not acceptable.
    #[error("Invalid project manifest: {0}")]
    InvalidManifest(String),
}

/// A project together with where it is stored.
///
/// A `Project` is created by [`parse_prj`] or [`create_prj`].
#[derive(Debug)]
pub struct Project {
    /// Folder that contains the project.
    root: PathBuf,
    /// Path of the `.nva_prj` file.
    manifest_path: PathBuf,
    /// Contents of the project file.
    manifest: ProjectManifest,
    /// Whether there are unsaved changes.
    dirty: bool,
}

impl Project {
    /// Folder that contains the project.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Path of the `.nva_prj` file.
    pub fn manifest_path(&self) -> &Path {
        &self.manifest_path
    }

    /// Contents of the project file.
    pub fn manifest(&self) -> &ProjectManifest {
        &self.manifest
    }

    /// Contents of the project file, for editing.
    ///
    /// Calling this marks the project as having unsaved changes.
    pub fn manifest_mut(&mut self) -> &mut ProjectManifest {
        self.dirty = true;
        &mut self.manifest
    }

    /// Whether there are unsaved changes.
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }
}

/// The format version written by this program.
const CURRENT_FORMAT: Version = Version::new(1, 0, 0);

/// Reads and checks the project file at `path`.
///
/// Only the project file is read. The documents and libraries it names are
/// not opened and do not have to exist.
///
/// # Errors
///
/// - [`ProjectError::Io`] if the file cannot be read.
/// - Any error of [`parse_prj_str`].
///
/// # Examples
///
/// ```no_run
/// use nova_parser::parser::prj_parser::parse_prj;
///
/// let project = parse_prj("demo/demo.nva_prj")?;
/// println!("{}", project.manifest().project.name);
/// # Ok::<(), nova_parser::parser::prj_parser::ProjectError>(())
/// ```
pub fn parse_prj(path: impl AsRef<Path>) -> Result<Project, ProjectError> {
    let manifest_path = path.as_ref().to_path_buf();
    let text = std::fs::read_to_string(&manifest_path)?;
    let manifest = parse_prj_str(&text)?;

    let root = match manifest_path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    };

    Ok(Project {
        root,
        manifest_path,
        manifest,
        dirty: false,
    })
}

/// Parses and checks the text of a project file.
///
/// # Errors
///
/// - [`ProjectError::UnsupportedVersion`] if the major number of
///   `format_version` is not supported.
/// - [`ProjectError::Parse`] if the text is not valid TOML or does not match
///   [`ProjectManifest`].
/// - [`ProjectError::InvalidManifest`] if [`validate_prj`] rejects it.
pub fn parse_prj_str(text: &str) -> Result<ProjectManifest, ProjectError> {
    match toml::from_str::<ProjectManifest>(text) {
        Ok(manifest) => {
            validate_prj(&manifest)?;
            Ok(manifest)
        }
        Err(error) => {
            // Another format may not match `ProjectManifest` at all, and then
            // its version explains more than the field that did not match.
            // It is looked up only on failure, so a good file is parsed once.
            check_format_version(text)?;
            Err(error.into())
        }
    }
}

/// Checks that the contents of a manifest are acceptable.
///
/// Files named by the manifest are not opened.
///
/// # Errors
///
/// - [`ProjectError::UnsupportedVersion`] if the major number of
///   `format_version` is not supported.
/// - [`ProjectError::InvalidManifest`] if
///   - the project name cannot be used as a file name,
///   - a document is not a relative path inside the project folder, or does
///     not end in `.nva_sch` (schematics) or `.nva_pcb` (board), or
///   - a variant has no name, or that of another one, and the same for a
///     simulation, a source of it and a column of the bill of materials, or
///   - a dependency table has no `version`, `path` or `git`, has both `path`
///     and `git`, has more than one of `branch`, `tag` and `rev`, or has one
///     of them without `git`.
pub fn validate_prj(manifest: &ProjectManifest) -> Result<(), ProjectError> {
    check_major(&manifest.format_version)?;
    check_name(&manifest.project.name)?;

    let documents = &manifest.documents;
    let schematics = std::iter::once(&documents.main_schematic).chain(&documents.schematics);
    for path in schematics {
        check_document(path, "nva_sch")?;
    }
    check_document(&documents.board, "nva_pcb")?;

    check_names("variant", manifest.variants.iter().map(|one| &one.name))?;
    let simulations = &manifest.simulations;
    check_names("simulation", simulations.iter().map(|one| &one.name))?;
    for simulation in simulations {
        check_names("source", simulation.sources.iter().map(|one| &one.name))?;
    }
    if let Some(bom) = &manifest.bom {
        check_names("column", bom.columns.iter().map(ProjectBomColumn::name))?;
        check_names("column", bom.group_by.iter())?;
    }

    for (name, dependency) in &manifest.dependencies {
        let Dependency::Detailed(detail) = dependency else {
            continue;
        };
        let refs = [&detail.branch, &detail.tag, &detail.rev]
            .into_iter()
            .flatten()
            .count();
        let problem = if detail.version.is_none() && detail.path.is_none() && detail.git.is_none() {
            "needs a `version`, `path` or `git`"
        } else if detail.path.is_some() && detail.git.is_some() {
            "cannot have both `path` and `git`"
        } else if refs > 1 {
            "can have only one of `branch`, `tag` and `rev`"
        } else if refs == 1 && detail.git.is_none() {
            "needs `git` to use `branch`, `tag` or `rev`"
        } else {
            continue;
        };
        return Err(invalid(format!("dependency {name:?} {problem}")));
    }
    Ok(())
}

/// Converts a manifest to the TOML text of a project file.
///
/// The result has no comments. Use [`save_prj`] to update an existing file
/// without losing them. The manifest is not validated.
///
/// # Errors
///
/// [`ProjectError::Serialize`] if a value cannot be written as TOML, for
/// example, a path that is not valid Unicode.
pub fn serialize_prj(manifest: &ProjectManifest) -> Result<String, ProjectError> {
    Ok(toml::to_string_pretty(manifest)?)
}

/// Writes the project file.
///
/// If the file exists, only the values that changed are rewritten, so that
/// comments and the spelling of other values are kept. Comments inside a
/// list that changed, or attached to a removed entry, are lost. The file is
/// replaced in one step, so a failed save leaves the old file.
///
/// # Errors
///
/// - [`ProjectError::InvalidManifest`] if [`validate_prj`] rejects the
///   manifest, or the existing file cannot be edited.
/// - [`ProjectError::Parse`] if the existing file is broken. It is not
///   overwritten.
/// - [`ProjectError::Serialize`] or [`ProjectError::Io`] if writing fails.
pub fn save_prj(project: &mut Project) -> Result<(), ProjectError> {
    validate_prj(&project.manifest)?;

    let text = match std::fs::read_to_string(&project.manifest_path) {
        Ok(old_text) => update_text(&old_text, &project.manifest)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            Some(serialize_prj(&project.manifest)?)
        }
        Err(e) => return Err(e.into()),
    };
    if let Some(text) = text {
        write_replacing(&project.manifest_path, &text)?;
    }
    project.dirty = false;
    Ok(())
}

/// Creates a new project called `name` in the folder `root`.
///
/// The folder is created if needed. It receives `<name>.nva_prj`, an empty
/// schematic and board, and a `lib` folder.
///
/// # Errors
///
/// - [`ProjectError::InvalidManifest`] if `name` cannot be used as a file
///   name. Nothing is created.
/// - [`ProjectError::Io`] if the folder already holds a project file or one
///   of the files to be created, or if writing fails. Existing files are not
///   overwritten.
///
/// # Examples
///
/// ```no_run
/// use nova_parser::parser::prj_parser::create_prj;
///
/// let project = create_prj("blink", "blink")?;
/// assert_eq!(project.manifest().project.name, "blink");
/// # Ok::<(), nova_parser::parser::prj_parser::ProjectError>(())
/// ```
pub fn create_prj(root: impl AsRef<Path>, name: &str) -> Result<Project, ProjectError> {
    check_name(name)?;
    let root = root.as_ref().to_path_buf();
    let manifest_path = root.join(format!("{name}.nva_prj"));
    let schematic = format!("{name}.nva_sch");
    let board = format!("{name}.nva_pcb");

    let manifest = ProjectManifest {
        format_version: CURRENT_FORMAT,
        project: ProjectMetadata {
            project_id: Uuid::new_v4(),
            name: name.to_string(),
            version: Version::new(0, 1, 0),
            description: String::new(),
            authors: Vec::new(),
            license: String::new(),
        },
        settings: ProjectSettings {
            unit: LengthUnit::default(),
            coordinate_resolution: CoordinateResolution::default(),
            language: "en-US".to_string(),
        },
        documents: ProjectDocuments {
            main_schematic: PathBuf::from(format!("./{schematic}")),
            schematics: Vec::new(),
            board: PathBuf::from(format!("./{board}")),
        },
        libraries: ProjectLibraries {
            symbols: vec!["lib/".into()],
            footprints: vec!["lib/".into()],
            models: vec!["lib/".into()],
        },
        variants: Vec::new(),
        simulations: Vec::new(),
        bom: None,
        heading: ProjectHeading::default(),
        dependencies: BTreeMap::new(),
        plugins: BTreeMap::new(),
        extensions: BTreeMap::new(),
    };
    let text = serialize_prj(&manifest)?;

    std::fs::create_dir_all(&root)?;
    check_is_free(&root, &[&schematic, &board])?;
    std::fs::create_dir_all(root.join("lib"))?;
    write_new(&root.join(schematic), "(schematic\n  (format 1))\n")?;
    write_new(&root.join(board), "(board\n  (format 1))\n")?;
    // Written last, so a project file never points at missing documents.
    write_new(&manifest_path, &text)?;

    Ok(Project {
        root,
        manifest_path,
        manifest,
        dirty: false,
    })
}

/// Converts the text of a project file to the current format version.
///
/// Format 1 is the only format so far, so there is nothing to convert yet:
/// a valid format 1 file is returned unchanged.
///
/// # Errors
///
/// Any error of [`parse_prj_str`]. Other major versions give
/// [`ProjectError::UnsupportedVersion`].
pub fn migrate_prj(text: &str) -> Result<String, ProjectError> {
    parse_prj_str(text)?;
    Ok(text.to_string())
}

fn invalid(message: impl Into<String>) -> ProjectError {
    ProjectError::InvalidManifest(message.into())
}

fn check_major(version: &Version) -> Result<(), ProjectError> {
    if version.major == CURRENT_FORMAT.major {
        Ok(())
    } else {
        Err(ProjectError::UnsupportedVersion(version.clone()))
    }
}

fn check_format_version(text: &str) -> Result<(), ProjectError> {
    let table: toml::Table = toml::from_str(text)?;
    let version = table
        .get("format_version")
        .and_then(toml::Value::as_str)
        .and_then(|v| Version::parse(v).ok());

    // A missing or malformed version is reported by the full parse.
    version.map_or(Ok(()), |v| check_major(&v))
}

fn check_name(name: &str) -> Result<(), ProjectError> {
    if !is_valid_file_name(name) {
        return Err(invalid(format!(
            "project name {name:?} cannot be used as a file name"
        )));
    }
    Ok(())
}

/// Checks that these things all have a name, and each one of its own.
fn check_names<'a>(
    what: &str,
    names: impl Iterator<Item = &'a String>,
) -> Result<(), ProjectError> {
    let mut known = HashSet::new();
    for name in names {
        if name.trim().is_empty() {
            return Err(invalid(format!("a {what} needs a name")));
        }
        if !known.insert(name) {
            return Err(invalid(format!("two {what}s are called {name:?}")));
        }
    }
    Ok(())
}

fn check_document(path: &Path, extension: &str) -> Result<(), ProjectError> {
    if !is_inside_folder(path) {
        return Err(invalid(format!(
            "document path {path:?} must be a relative path inside the project folder"
        )));
    }
    if path.extension().is_none_or(|e| e != extension) {
        return Err(invalid(format!(
            "document path {path:?} must end in .{extension}"
        )));
    }
    Ok(())
}

/// Fails if `root` holds a project file or one of `names`.
fn check_is_free(root: &Path, names: &[&str]) -> Result<(), ProjectError> {
    for entry in std::fs::read_dir(root)? {
        let path = entry?.path();
        let is_project = path.extension().is_some_and(|e| e == "nva_prj");
        let is_taken = names
            .iter()
            .any(|n| path.file_name().is_some_and(|f| f == *n));
        if is_project || is_taken {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                format!("{} already exists", path.display()),
            )
            .into());
        }
    }
    Ok(())
}

/// Applies the difference between the existing file and `manifest` to the
/// existing file. Returns `None` if they mean the same.
fn update_text(old_text: &str, manifest: &ProjectManifest) -> Result<Option<String>, ProjectError> {
    // Both sides go through the same conversion, so that only real changes
    // differ, not spellings such as `1.0.0` and `^1.0.0`. Tables are compared,
    // not manifests: paths such as `lib` and `lib/` are equal as `PathBuf`.
    let old_manifest: ProjectManifest = toml::from_str(old_text)?;
    let old = toml::Table::try_from(&old_manifest)?;
    let new = toml::Table::try_from(manifest)?;
    if old == new {
        // The usual case: no text has to be written or edited.
        return Ok(None);
    }

    let parse = |text: &str| {
        text.parse::<DocumentMut>()
            .map_err(|e| invalid(e.to_string()))
    };
    let mut document = parse(old_text)?;
    let source = parse(&serialize_prj(manifest)?)?;
    apply_changes(document.as_table_mut(), source.as_table(), &old, &new);
    Ok(Some(document.to_string()))
}

fn apply_changes(
    target: &mut dyn TableLike,
    source: &dyn TableLike,
    old: &toml::Table,
    new: &toml::Table,
) {
    for key in old.keys().filter(|k| !new.contains_key(*k)) {
        target.remove(key);
    }
    for (key, new_value) in new {
        let old_value = old.get(key);
        if old_value == Some(new_value) {
            continue;
        }
        let Some(source_item) = source.get(key) else {
            continue;
        };
        match (target.get_mut(key), old_value, new_value) {
            (Some(item), Some(toml::Value::Table(old)), toml::Value::Table(new))
                if item.is_table_like() && source_item.is_table_like() =>
            {
                if let (Some(t), Some(s)) = (item.as_table_like_mut(), source_item.as_table_like())
                {
                    apply_changes(t, s, old, new);
                }
            }
            (Some(item), ..) => replace_item(item, source_item),
            (None, ..) => {
                target.insert(key, source_item.clone());
            }
        }
    }
}

/// Replaces `item`, keeping the comment that follows a value.
fn replace_item(item: &mut Item, source: &Item) {
    let decor = item.as_value().map(|v| v.decor().clone());
    *item = source.clone();
    if let (Some(decor), Some(value)) = (decor, item.as_value_mut()) {
        *value.decor_mut() = decor;
    }
}
