//! What a project file lists of its schematic: sheets, variants, simulations,
//! the columns of the bill of materials and the title block.

use nova_core::{Analysis, BomColumn, BomLayout, Heading, Schematic, Simulation, Source, Variant};

use crate::parser::prj_parser::{
    ProjectAnalysis, ProjectBom, ProjectBomColumn, ProjectDocuments, ProjectHeading,
    ProjectManifest, ProjectSimulation, ProjectSource, ProjectVariant, SourceKind,
};
use crate::parser::project::{plain_path, sheet_files};

/// Gives a schematic what its project file lists: the variants, the simulations,
/// how the bill of materials is laid out and the title block.
pub fn take_lists(schematic: &mut Schematic, manifest: &ProjectManifest) {
    schematic.variants = listed_variants(manifest);
    schematic.simulations = manifest.simulations.iter().map(simulation_of).collect();
    schematic.bom = manifest.bom.as_ref().map_or_default(layout_of);
    schematic.heading = heading_of(&manifest.heading);
}

fn heading_of(listed: &ProjectHeading) -> Heading {
    let ProjectHeading {
        title,
        company,
        revision,
        date,
        notes,
    } = listed.clone();
    Heading {
        title,
        company,
        revision,
        date,
        notes,
    }
}

/// The opposite of [`heading_of`].
fn listed_heading(heading: &Heading) -> ProjectHeading {
    let Heading {
        title,
        company,
        revision,
        date,
        notes,
    } = heading.clone();
    ProjectHeading {
        title,
        company,
        revision,
        date,
        notes,
    }
}

fn layout_of(listed: &ProjectBom) -> BomLayout {
    let columns = listed.columns.iter().map(|column| match column.clone() {
        ProjectBomColumn::Named(name) => BomColumn::new(name),
        ProjectBomColumn::Titled { name, title } => BomColumn { name, title },
    });
    BomLayout {
        columns: columns.collect(),
        group_by: listed.group_by.clone(),
    }
}

/// The opposite of [`layout_of`], unless there is nothing to say.
fn listed_layout(layout: &BomLayout) -> Option<ProjectBom> {
    let columns = layout.columns.iter().cloned();
    let columns = columns.map(|BomColumn { name, title }| match title.is_empty() {
        true => ProjectBomColumn::Named(name),
        false => ProjectBomColumn::Titled { name, title },
    });
    (*layout != BomLayout::default()).then(|| ProjectBom {
        columns: columns.collect(),
        group_by: layout.group_by.clone(),
    })
}

/// The variants of a design, which its project file lists.
fn listed_variants(manifest: &ProjectManifest) -> Vec<Variant> {
    let variants = manifest.variants.iter().map(|variant| Variant {
        name: variant.name.clone(),
        about: variant.description.clone(),
    });
    variants.collect()
}

fn simulation_of(listed: &ProjectSimulation) -> Simulation {
    let analysis = match listed.analysis.clone() {
        ProjectAnalysis::Point => Analysis::Point,
        ProjectAnalysis::Sweep {
            source,
            from,
            to,
            step,
        } => Analysis::Sweep {
            source,
            from,
            to,
            step,
        },
        ProjectAnalysis::Frequency { from, to, points } => Analysis::Frequency { from, to, points },
        ProjectAnalysis::Time { stop, step } => Analysis::Time { stop, step },
    };
    let sources = listed.sources.iter().cloned().map(|source| Source {
        name: source.name,
        is_current: source.kind == SourceKind::Current,
        plus: source.plus,
        minus: source.minus,
        drive: source.drive,
    });
    Simulation {
        name: listed.name.clone(),
        analysis,
        ground: listed.ground.clone(),
        sources: sources.collect(),
        probes: listed.probes.clone(),
    }
}

/// The opposite of [`simulation_of`].
fn listed_simulation(simulation: &Simulation) -> ProjectSimulation {
    let analysis = match simulation.analysis.clone() {
        Analysis::Point => ProjectAnalysis::Point,
        Analysis::Sweep {
            source,
            from,
            to,
            step,
        } => ProjectAnalysis::Sweep {
            source,
            from,
            to,
            step,
        },
        Analysis::Frequency { from, to, points } => ProjectAnalysis::Frequency { from, to, points },
        Analysis::Time { stop, step } => ProjectAnalysis::Time { stop, step },
    };
    let sources = simulation.sources.iter().cloned();
    let sources = sources.map(|source| ProjectSource {
        name: source.name,
        kind: match source.is_current {
            true => SourceKind::Current,
            false => SourceKind::Voltage,
        },
        plus: source.plus,
        minus: source.minus,
        drive: source.drive,
    });
    ProjectSimulation {
        name: simulation.name.clone(),
        analysis,
        ground: simulation.ground.clone(),
        probes: simulation.probes.clone(),
        sources: sources.collect(),
    }
}

/// Lists the sheets, the variants, the simulations, the bill of materials and the
/// title block of a schematic in what a project file says. Sheets that were
/// listed keep their spelling, and the file of the first one stays the same.
///
/// Returns whether that changed something.
///
/// # Examples
///
/// ```
/// use nova_core::{Schematic, Sheet};
/// use nova_parser::parser::prj_parser::parse_prj_str;
/// use nova_parser::parser::project::list_schematic;
///
/// let mut manifest = parse_prj_str(r#"
///     format_version = "1.0.0"
///     [project]
///     id = "550e8400-e29b-41d4-a716-446655440000"
///     name = "blink"
///     version = "0.1.0"
///     license = "MIT"
///     [settings]
///     coordinate_resolution = "1nm"
///     language = "en-US"
///     [documents]
///     main-schematic = "./blink.nva_sch"
///     board = "./blink.nva_pcb"
///     [libraries]
/// "#)?;
/// let mut schematic = Schematic::default();
/// schematic.sheets.push(Sheet::new("Power", "power.nva_sch"));
/// assert!(list_schematic(&mut manifest, &schematic));
/// assert_eq!(manifest.documents.schematics, ["./power.nva_sch"].map(std::path::PathBuf::from));
/// assert!(!list_schematic(&mut manifest, &schematic));
/// # Ok::<(), nova_parser::parser::prj_parser::ProjectError>(())
/// ```
pub fn list_schematic(manifest: &mut ProjectManifest, schematic: &Schematic) -> bool {
    let simulations = schematic.simulations.iter().map(listed_simulation);
    let simulations: Vec<_> = simulations.collect();
    let mut is_other = simulations != manifest.simulations;
    manifest.simulations = simulations;
    let is_as_listed = manifest.bom.as_ref().map_or_default(layout_of) == schematic.bom;
    if !is_as_listed {
        is_other = true;
        manifest.bom = listed_layout(&schematic.bom);
    }
    let heading = listed_heading(&schematic.heading);
    is_other |= heading != manifest.heading;
    manifest.heading = heading;
    if listed_variants(manifest) != schematic.variants {
        is_other = true;
        let variants = schematic.variants.iter().map(|variant| ProjectVariant {
            name: variant.name.clone(),
            description: variant.about.clone(),
        });
        manifest.variants = variants.collect();
    }
    list_sheets(&mut manifest.documents, schematic) || is_other
}

fn list_sheets(documents: &mut ProjectDocuments, schematic: &Schematic) -> bool {
    let further = schematic.sheets.iter().skip(1).map(|sheet| &sheet.file);
    if further.clone().eq(sheet_files(documents).iter().skip(1)) {
        return false;
    }
    let old = &documents.schematics;
    let spelled = |name: &String| {
        let old = old.iter().find(|path| plain_path(path) == *name);
        old.cloned().unwrap_or_else(|| format!("./{name}").into())
    };
    documents.schematics = further.map(spelled).collect();
    true
}
