//! `nova sim`: finding out how the schematic works.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use nova_core::{Analysis, Project, Simulation};
use nova_parser::parser::models::model_files;
use nova_sim::{
    Engine, Kind, Limits, Models, Outcome as Results, SimulationError, Trace, Trouble, Unit,
    Values, Waves, circuit, write_value,
};
use serde_json::{Value, json};

use crate::export::{emit, open_in, write_new_output};
use crate::{Outcome, cell, count, open, table};

/// Lists the simulations of a project.
pub(crate) fn list(path: &Path) -> Result<Outcome, String> {
    let project = open(path)?;
    let simulations = &project.schematic.simulations;
    let rows: Vec<Vec<String>> = (simulations.iter())
        .map(|simulation| {
            let sources = simulation.sources.iter();
            let sources: Vec<&str> = sources.map(|source| source.name.as_str()).collect();
            vec![
                simulation.name.clone(),
                simulation.analysis.name().to_string(),
                range(&simulation.analysis),
                cell(Some(&sources.join(" "))),
                cell(Some(&simulation.probes.join(" "))),
            ]
        })
        .collect();
    let json: Vec<Value> = simulations.iter().map(simulation_json).collect();
    Ok(Outcome {
        lines: table(&rows),
        summary: count(simulations.len(), "simulation"),
        json: json!({ "simulations": json }),
        found: false,
    })
}

/// What an analysis goes along, such as `1 Hz to 1 MHz`.
fn range(analysis: &Analysis) -> String {
    match analysis {
        Analysis::Point => "-".to_string(),
        Analysis::Sweep {
            source, from, to, ..
        } => format!("{source} {from} to {to}"),
        Analysis::Frequency { from, to, .. } => format!("{from} to {to}"),
        Analysis::Time { stop, .. } => format!("up to {stop}"),
    }
}

fn simulation_json(simulation: &Simulation) -> Value {
    let sources = simulation.sources.iter();
    let sources: Vec<Value> = sources
        .map(|source| {
            json!({
                "name": source.name,
                "kind": if source.is_current { "current" } else { "voltage" },
                "plus": source.plus,
                "minus": source.minus,
                "drive": source.drive,
            })
        })
        .collect();
    json!({
        "name": simulation.name,
        "analysis": simulation.analysis.name(),
        "ground": simulation.ground,
        "sources": sources,
        "probes": simulation.probes,
    })
}

/// Lists the models that parts can have.
pub(crate) fn models(path: &Path) -> Result<Outcome, String> {
    let models = read_models(path)?;
    let mut rows = Vec::new();
    let mut json = Vec::new();
    let mut useless = 0;
    for model in models.all() {
        // What only serves other models is not for parts.
        if model.kind == Kind::Inner && model.trouble.is_none() {
            continue;
        }
        let trouble = models.find(&model.name).err();
        useless += usize::from(trouble.is_some());
        let nodes = model.nodes.join(" ");
        let note = trouble.as_deref().unwrap_or(&nodes);
        rows.push(vec![
            model.name.clone(),
            kind_name(model.kind).to_string(),
            model.file.clone(),
            note.to_string(),
        ]);
        json.push(json!({
            "name": model.name,
            "kind": kind_name(model.kind),
            "file": model.file,
            "nodes": model.nodes,
            "trouble": trouble,
        }));
    }
    let total = count(rows.len(), "model");
    let summary = match useless {
        0 => total,
        _ => format!("{total}, {useless} of them of no use"),
    };
    Ok(Outcome {
        lines: table(&rows),
        summary,
        json: json!({ "models": json }),
        found: useless > 0,
    })
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Diode => "diode",
        Kind::Bipolar => "bipolar",
        Kind::Mosfet | Kind::PowerMosfet => "mosfet",
        Kind::Junction => "jfet",
        Kind::Circuit => "circuit",
        Kind::Inner => "other",
    }
}

fn read_models(path: &Path) -> Result<Models, String> {
    let mut models = Models::default();
    for file in model_files(path).map_err(|error| error.to_string())? {
        models.add(&file.name, &file.text);
    }
    Ok(models)
}

/// The simulations that are asked for, whatever the case of the name, or all
/// of them without one.
fn chosen<'a>(project: &'a Project, name: Option<&str>) -> Result<Vec<&'a Simulation>, String> {
    let simulations = &project.schematic.simulations;
    if simulations.is_empty() {
        return Err("the project has no simulations".to_string());
    }
    let Some(wanted) = name else {
        return Ok(simulations.iter().collect());
    };
    let same = simulations.iter().find(|one| one.name == wanted);
    let small = wanted.to_lowercase();
    let mut others = simulations.iter();
    match same.or_else(|| others.find(|one| one.name.to_lowercase() == small)) {
        Some(simulation) => Ok(vec![simulation]),
        None => {
            let names = names(simulations.iter());
            Err(format!("there is no simulation {wanted:?}, only {names}"))
        }
    }
}

fn names<'a>(simulations: impl Iterator<Item = &'a Simulation>) -> String {
    let names: Vec<&str> = simulations.map(|one| one.name.as_str()).collect();
    names.join(", ")
}

/// The one simulation that a file is written for.
fn only<'a>(simulations: &[&'a Simulation]) -> Result<&'a Simulation, String> {
    match simulations {
        [one] => Ok(one),
        several => Err(format!(
            "say which one with `--name`: {}",
            names(several.iter().copied())
        )),
    }
}

/// Writes what ngspice gets for a simulation.
pub(crate) fn netlist(
    path: &Path,
    name: Option<&str>,
    variant: Option<&str>,
    output: Option<&Path>,
) -> Result<Outcome, String> {
    let project = open_in(path, variant)?;
    let simulation = only(&chosen(&project, name)?)?;
    let models = read_models(path)?;
    match circuit(&project, simulation, &models) {
        Ok(circuit) => {
            let json = json!({ "simulation": simulation.name, "netlist": circuit.text() });
            emit(circuit.text(), output, &simulation.name, json)
        }
        Err(troubles) => Ok(failed(simulation, &troubles)),
    }
}

/// What is told about a simulation that something in the design prevents.
fn failed(simulation: &Simulation, troubles: &[Trouble]) -> Outcome {
    Outcome {
        lines: troubles.iter().map(|one| one.message.clone()).collect(),
        summary: count(troubles.len(), "problem"),
        json: json!({ "simulation": simulation.name, "problems": messages(troubles) }),
        found: true,
    }
}

fn messages(troubles: &[Trouble]) -> Vec<&str> {
    troubles.iter().map(|one| one.message.as_str()).collect()
}

/// Works out simulations and shows what is most telling, or writes all values
/// of one to a file.
pub(crate) fn run(
    path: &Path,
    name: Option<&str>,
    variant: Option<&str>,
    output: Option<&Path>,
    limit: u32,
) -> Result<Outcome, String> {
    let project = open_in(path, variant)?;
    let simulations = chosen(&project, name)?;
    if output.is_some() {
        only(&simulations)?;
    }
    let models = read_models(path)?;
    let engine = Engine::find().ok_or(
        "ngspice was not found: install it from https://ngspice.sourceforge.io, or say where it \
         is with the variable NOVA_NGSPICE",
    )?;
    let limits = Limits {
        time: Duration::from_secs(limit.into()),
        ..Limits::default()
    };

    let mut outcome = Outcome {
        lines: Vec::new(),
        summary: String::new(),
        json: Value::Null,
        found: false,
    };
    let mut json = Vec::new();
    let mut problems = 0;
    for simulation in &simulations {
        let results = match circuit(&project, simulation, &models) {
            Ok(circuit) => match engine.run(&circuit, limits, &AtomicBool::new(false)) {
                Err(SimulationError::Failed(troubles)) => Err(troubles),
                Err(error) => return Err(format!("{}: {error}", simulation.name)),
                Ok(results) => Ok(results),
            },
            Err(troubles) => Err(troubles),
        };
        // Which of several this is about.
        let is_alone = simulations.len() == 1;
        if !is_alone {
            outcome.lines.push(format!("{}:", simulation.name));
        }
        let indent = if is_alone { "" } else { "  " };
        let lines = match &results {
            Ok(results) => {
                if let Some(output) = output {
                    write_new_output(output, results.waves.csv())?;
                }
                let notes = results.notes.iter();
                let notes = notes.map(|note| format!("note: {}", note.message));
                show(&results.waves).into_iter().chain(notes).collect()
            }
            Err(troubles) => {
                problems += troubles.len();
                failed(simulation, troubles).lines
            }
        };
        let lines = lines.iter().map(|line| format!("{indent}{line}"));
        outcome.lines.extend(lines);
        json.push(match &results {
            Ok(results) => results_json(simulation, results),
            Err(troubles) => json!({ "name": simulation.name, "problems": messages(troubles) }),
        });
    }
    outcome.found = problems > 0;
    outcome.summary = match (problems, output) {
        (0, Some(output)) => format!("wrote {}", output.display()),
        (0, None) => count(simulations.len(), "simulation"),
        _ => count(problems, "problem"),
    };
    let file = output.filter(|_| problems == 0);
    let file = file.map(|output| output.display().to_string());
    outcome.json = json!({ "simulations": json, "file": file });
    Ok(outcome)
}

/// The most telling values of each trace.
fn show(waves: &Waves) -> Vec<String> {
    let Some(axis) = &waves.axis else {
        let rows = waves.traces.iter().map(|trace| {
            let value = trace.values.sizes().first().copied().unwrap_or(f64::NAN);
            vec![trace.name.clone(), write_value(value, trace.unit)]
        });
        return table(&rows.collect::<Vec<_>>());
    };
    let titles = ["", "lowest", "at", "highest", "at", "last"];
    let mut rows = vec![titles.map(str::to_string).to_vec()];
    for trace in &waves.traces {
        let sizes = trace.values.sizes();
        let unit = shown_unit(trace);
        let place = |at: Option<usize>| match at {
            Some(at) => [
                write_value(sizes[at], unit),
                write_value(axis.values[at], axis.unit),
            ],
            None => ["-".to_string(), "-".to_string()],
        };
        let places = 0..sizes.len().min(axis.values.len());
        let by_size = |a: &usize, b: &usize| sizes[*a].total_cmp(&sizes[*b]);
        // The first one of those that are the same.
        let highest = places.clone().rev().max_by(by_size);
        let mut row = vec![trace.name.clone()];
        row.extend(place(places.clone().min_by(by_size)));
        row.extend(place(highest));
        row.push(place(places.last())[0].clone());
        rows.push(row);
    }
    table(&rows)
}

/// The unit of what [`Values::sizes`] gives.
fn shown_unit(trace: &Trace) -> Unit {
    match trace.values {
        Values::Real(_) => trace.unit,
        Values::Complex(_) => Unit::Decibel,
    }
}

fn results_json(simulation: &Simulation, results: &Results) -> Value {
    let waves = &results.waves;
    let traces = waves.traces.iter().map(|trace| match &trace.values {
        Values::Real(values) => json!({
            "name": trace.name,
            "unit": trace.unit.sign(),
            "values": values,
        }),
        Values::Complex(values) => json!({
            "name": trace.name,
            "unit": trace.unit.sign(),
            "real": values.iter().map(|[real, _]| real).collect::<Vec<_>>(),
            "imaginary": values.iter().map(|[_, imaginary]| imaginary).collect::<Vec<_>>(),
        }),
    });
    json!({
        "name": simulation.name,
        "axis": waves.axis.as_ref().map(|axis| json!({
            "name": axis.name,
            "unit": axis.unit.sign(),
            "values": axis.values,
        })),
        "traces": traces.collect::<Vec<_>>(),
        "notes": messages(&results.notes),
    })
}
