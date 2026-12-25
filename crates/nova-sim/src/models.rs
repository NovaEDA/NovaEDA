//! Models of parts, as their makers publish them.
//!
//! They are text files with `.model` lines for transistors and diodes, and
//! `.subckt` blocks for everything else. ngspice would also run commands and
//! read files if a model asks for it. So every line is looked at, comments are
//! left out, and what is not known to be harmless makes a model useless instead
//! of getting through.

use std::collections::{BTreeMap, BTreeSet};

/// What kind of device a model describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A diode: anode, cathode.
    Diode,
    /// A bipolar transistor: collector, base, emitter.
    Bipolar,
    /// A field effect transistor in a chip: drain, gate, source, bulk.
    Mosfet,
    /// A single field effect transistor for power: drain, gate, source.
    PowerMosfet,
    /// A junction field effect transistor: drain, gate, source.
    Junction,
    /// A circuit of its own, with nodes that it names.
    Circuit,
    /// Something that is only used inside of other models.
    Inner,
}

/// The kinds of `.model` lines that are let through.
const KINDS: [(&str, Kind); 24] = [
    ("d", Kind::Diode),
    ("npn", Kind::Bipolar),
    ("pnp", Kind::Bipolar),
    ("lpnp", Kind::Bipolar),
    ("nmos", Kind::Mosfet),
    ("pmos", Kind::Mosfet),
    ("vdmos", Kind::PowerMosfet),
    ("vdmosn", Kind::PowerMosfet),
    ("vdmosp", Kind::PowerMosfet),
    ("njf", Kind::Junction),
    ("pjf", Kind::Junction),
    ("nmf", Kind::Inner),
    ("pmf", Kind::Inner),
    ("r", Kind::Inner),
    ("res", Kind::Inner),
    ("c", Kind::Inner),
    ("cap", Kind::Inner),
    ("l", Kind::Inner),
    ("ind", Kind::Inner),
    ("sw", Kind::Inner),
    ("csw", Kind::Inner),
    ("vswitch", Kind::Inner),
    ("iswitch", Kind::Inner),
    ("ltra", Kind::Inner),
];

/// The first letters of the devices that are let through in a circuit. Those
/// that are missing can load programs or files.
const DEVICES: &str = "bcdefghijklmoqrstvwxz";

/// What is let through besides devices.
const COMMANDS: [&str; 12] = [
    ".model", ".param", ".params", ".func", ".subckt", ".ends", ".if", ".elseif", ".else",
    ".endif", ".ic", ".nodeset",
];

/// How many lines the models of one simulation have at most, with those of a
/// circuit as often as it is used. A few circuits that use one another can
/// stand for more than any computer could hold.
const MOST_LINES: usize = 1_000_000;

/// One model of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    /// Its name as the file has it.
    pub name: String,
    /// What it describes.
    pub kind: Kind,
    /// The file it is from.
    pub file: String,
    /// What a circuit calls its nodes. Empty for the other kinds, whose nodes
    /// are always the same.
    pub nodes: Vec<String>,
    /// Why it cannot be used, if it cannot.
    pub trouble: Option<String>,
    lines: Vec<String>,
}

/// The models of all files.
#[derive(Debug, Clone, Default)]
pub struct Models {
    models: Vec<Model>,
    /// The models of each name in small letters.
    by_name: BTreeMap<String, Vec<usize>>,
    /// The parameters that a file has for all of its models.
    shared: BTreeMap<String, Vec<String>>,
}

impl Models {
    /// Adds the models of a file. `file` is what to call it.
    ///
    /// A file that is no file of models adds nothing.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_sim::{Kind, Models};
    ///
    /// let mut models = Models::default();
    /// models.add("diodes.lib", "* Small signal\n.model 1N4148 D(IS=2.52n\n+ RS=.568)");
    /// let model = models.find("1n4148")?;
    /// assert_eq!((model.name.as_str(), model.kind), ("1N4148", Kind::Diode));
    /// # Ok::<(), String>(())
    /// ```
    pub fn add(&mut self, file: &str, text: &str) {
        let mut open: Option<(Model, usize)> = None;
        for line in statements(text) {
            let command = word(&line, 0).to_ascii_lowercase();
            if let Some((model, depth)) = &mut open {
                match command.as_str() {
                    ".subckt" => {
                        *depth += 1;
                        let inside = "there is another `.subckt` in it".to_string();
                        model.trouble.get_or_insert(inside);
                    }
                    ".ends" => *depth -= 1,
                    _ => {}
                }
                if *depth == 0 {
                    model.lines.push(".ends".to_string());
                    let (model, _) = open.take().expect("it is open");
                    self.put(model);
                    continue;
                }
                if model.trouble.is_none() {
                    model.trouble = check(&line, true).err();
                }
                model.lines.push(line);
                continue;
            }
            match command.as_str() {
                ".model" => self.put(single(file, line)),
                ".subckt" => open = Some((circuit(file, line), 1)),
                ".param" | ".params" | ".func" if check(&line, false).is_ok() => {
                    let shared = self.shared.entry(file.to_string()).or_default();
                    shared.push(line);
                }
                ".end" => break,
                _ => {}
            }
        }
        if let Some((mut model, _)) = open {
            model.trouble = Some("its `.ends` is missing".to_string());
            self.put(model);
        }
    }

    fn put(&mut self, model: Model) {
        let name = model.name.to_ascii_lowercase();
        self.by_name
            .entry(name)
            .or_default()
            .push(self.models.len());
        self.models.push(model);
    }

    /// All models, in the order of their names.
    pub fn all(&self) -> impl Iterator<Item = &Model> {
        self.by_name.values().flatten().map(|at| &self.models[*at])
    }

    /// Whether there is a model of this name, in small or large letters.
    pub fn has(&self, name: &str) -> bool {
        self.by_name.contains_key(&name.trim().to_ascii_lowercase())
    }

    /// The model of this name, in small or large letters.
    ///
    /// # Errors
    ///
    /// Returns what to tell the user if there is none, if it cannot be used,
    /// or if two files have different ones.
    pub fn find(&self, name: &str) -> Result<&Model, String> {
        let found = self.by_name.get(&name.trim().to_ascii_lowercase());
        let Some([first, others @ ..]) = found.map(Vec::as_slice) else {
            return Err(format!("no file of the libraries has the model {name:?}"));
        };
        let first = &self.models[*first];
        let mut others = others.iter().map(|at| &self.models[*at]);
        if let Some(other) = others.find(|other| other.lines != first.lines) {
            return Err(match first.file == other.file {
                true => format!("{} has two models {name:?}", first.file),
                false => format!(
                    "{} and {} have different models {name:?}",
                    first.file, other.file
                ),
            });
        }
        match &first.trouble {
            Some(trouble) => Err(format!(
                "the model {name:?} of {} cannot be used: {trouble}",
                first.file
            )),
            None => Ok(first),
        }
    }

    /// The lines of these models, which may be there several times, and of all
    /// that they need.
    ///
    /// # Errors
    ///
    /// Returns what to tell the user if a model that is needed cannot be used,
    /// or if they are too large.
    pub(crate) fn lines<'a>(&'a self, wanted: &[&'a Model]) -> Result<Vec<&'a str>, String> {
        let mut sizes = BTreeMap::new();
        let all = wanted.iter().map(|model| self.size(model, &mut sizes));
        if all.fold(0, usize::saturating_add) > MOST_LINES {
            return Err("the models are too large, or a circuit uses itself".to_string());
        }
        let mut waiting: Vec<&Model> = wanted.to_vec();
        let mut known: BTreeSet<String> = waiting
            .iter()
            .map(|model| model.name.to_ascii_lowercase())
            .collect();
        waiting.dedup_by_key(|model| model.name.to_ascii_lowercase());
        let mut files = BTreeSet::new();
        let mut lines: Vec<&str> = Vec::new();
        while let Some(model) = waiting.pop() {
            let shared = files
                .insert(&model.file)
                .then(|| self.shared.get(&model.file));
            let shared = shared.flatten().into_iter().flatten();
            for line in shared.chain(&model.lines) {
                lines.push(line);
                for word in line.split(|letter: char| " \t(){}=,'".contains(letter)) {
                    let name = word.to_ascii_lowercase();
                    if self.by_name.contains_key(&name) && known.insert(name) {
                        waiting.push(self.find(word)?);
                    }
                }
            }
        }
        Ok(lines)
    }

    /// How many lines a model stands for, with those of the circuits it uses.
    /// One that uses itself is larger than anything.
    fn size(&self, model: &Model, sizes: &mut BTreeMap<String, usize>) -> usize {
        let name = model.name.to_ascii_lowercase();
        if let Some(size) = sizes.get(&name) {
            return *size;
        }
        sizes.insert(name.clone(), usize::MAX);
        let mut size = model.lines.len();
        for line in &model.lines {
            if !line.starts_with(['x', 'X']) {
                continue;
            }
            for word in line.split_whitespace().skip(1) {
                let used = self.by_name.get(&word.to_ascii_lowercase());
                if let Some(at) = used.and_then(|used| used.first()) {
                    size = size.saturating_add(self.size(&self.models[*at], sizes));
                }
            }
        }
        sizes.insert(name, size);
        size
    }
}

/// The lines of a file without comments, each with those that go on with it.
fn statements(text: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('*') || line.starts_with('$') {
            continue;
        }
        let ends = [";", "//", " $", "\t$"].into_iter();
        let end = ends.filter_map(|sign| line.find(sign)).min();
        // The sign for a millionth, in whatever way the file has it.
        let line = line[..end.unwrap_or(line.len())].replace(['\u{b5}', '\u{3bc}'], "u");
        let line = line.trim_end();
        match (line.strip_prefix('+'), found.last_mut()) {
            (Some(more), Some(before)) => {
                before.push(' ');
                before.push_str(more.trim_start());
            }
            _ if line.is_empty() => {}
            _ => found.push(line.to_string()),
        }
    }
    found
}

/// A word of a line, or nothing.
fn word(line: &str, at: usize) -> &str {
    line.split_whitespace().nth(at).unwrap_or_default()
}

/// Reads a `.model` line.
fn single(file: &str, line: String) -> Model {
    let kind = model_kind(&line);
    let mut trouble = check(&line, false).err();
    if kind == Some(Kind::Inner) && trouble.is_none() {
        trouble = Some("it is no part by itself".to_string());
    }
    Model {
        name: model_name(&line).to_string(),
        kind: kind.unwrap_or(Kind::Inner),
        file: file.to_string(),
        nodes: Vec::new(),
        trouble,
        lines: vec![line],
    }
}

/// The name on a `.model` line. A `(` can follow it at once.
fn model_name(line: &str) -> &str {
    word(line, 1).split('(').next().unwrap_or_default()
}

/// What a `.model` line describes, if that is let through.
fn model_kind(line: &str) -> Option<Kind> {
    let after = line.split_once(char::is_whitespace)?.1.trim_start();
    let after = after.strip_prefix(model_name(line))?;
    let after = after.trim_start_matches(|letter: char| letter == '(' || letter.is_whitespace());
    // `d_process` is not the diode `d`, but something that starts a program.
    let end = after.find(|letter: char| !letter.is_ascii_alphanumeric() && letter != '_');
    let kind = after[..end.unwrap_or(after.len())].to_ascii_lowercase();
    let known = KINDS.iter().find(|(name, _)| *name == kind);
    known.map(|(_, kind)| *kind)
}

/// Reads the first line of a `.subckt` block.
fn circuit(file: &str, line: String) -> Model {
    let words = line.split_whitespace().skip(2);
    let nodes = words.take_while(|word| {
        !word.contains('=')
            && !word.eq_ignore_ascii_case("params:")
            && !word.eq_ignore_ascii_case("optional:")
    });
    // `gain = 2` has the name of the parameter before the sign.
    let mut nodes: Vec<String> = nodes.map(str::to_string).collect();
    let next = line.split_whitespace().nth(2 + nodes.len());
    if next.is_some_and(|word| word.starts_with('=')) {
        nodes.pop();
    }
    let trouble = check(&line, true).err();
    Model {
        name: word(&line, 1).to_string(),
        kind: Kind::Circuit,
        file: file.to_string(),
        trouble: trouble.or_else(|| nodes.is_empty().then(|| "it has no nodes".to_string())),
        nodes,
        lines: vec![line],
    }
}

/// Checks that a line can do no harm.
fn check(line: &str, is_in_circuit: bool) -> Result<(), String> {
    if let Some(letter) = line.chars().find(|letter| {
        !matches!(letter, ' '..='~' | '\t') || matches!(letter, '"' | '`' | '\\' | '$')
    }) {
        return Err(format!("it has the letter {letter:?}"));
    }
    let words = line.split(|letter: char| !letter.is_ascii_alphanumeric() && letter != '_');
    // Some devices take the name of a file.
    if let Some(word) = { words }.find(|word| word.to_ascii_lowercase().contains("file")) {
        return Err(format!("it has the word {word:?}"));
    }
    let first = word(line, 0).to_ascii_lowercase();
    if first.starts_with('.') {
        if !COMMANDS.contains(&first.as_str()) {
            return Err(format!("`{first}` is not known"));
        }
        if first == ".model" && model_kind(line).is_none() {
            let kind = word(line, 2).split('(').next().unwrap_or_default();
            return Err(format!("a model of the kind {kind:?} is not known"));
        }
        return Ok(());
    }
    let is_known = first.starts_with(|letter: char| DEVICES.contains(letter));
    match is_in_circuit && is_known {
        true => Ok(()),
        false => Err(format!("a device like {:?} is not known", word(line, 0))),
    }
}
