//! Versions of a design that are built with other parts on the same board.

use std::borrow::Cow;
use std::collections::BTreeMap;

use super::{Fields, PlacedSymbol, Project, Schematic};
use crate::{Command, Object};

/// A version of the design in which some parts have another value, are others
/// or are left out. The board is the same for all of them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Variant {
    /// What it is called, such as `Lite`. No two have the same name.
    pub name: String,
    /// What it is for. It may be empty.
    pub about: String,
}

/// What is different about a part in one [`Variant`]. What is `None` is as in
/// the design itself.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Variation {
    /// Whether it is put on the board.
    pub is_fitted: Option<bool>,
    /// Its value.
    pub value: Option<String>,
    /// The library symbol that is used instead. Its pins have to be where
    /// those of the other one are.
    pub lib: Option<String>,
    /// What else is said about it, by name.
    pub fields: Fields,
}

impl Variation {
    /// Whether nothing is different.
    pub fn is_empty(&self) -> bool {
        *self == Variation::default()
    }
}

/// Whether something of the schematic is built, and with what.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Build {
    /// Whether it is not put on the board, unless a variant says so. Its place
    /// on the board stays.
    pub is_left_out: bool,
    /// What is different in variants, by their names. Of a block only whether
    /// it is fitted counts.
    pub variants: BTreeMap<String, Variation>,
}

impl Build {
    /// Sets what is different in a variant.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::{Build, Variation};
    ///
    /// let mut build = Build::default();
    /// let is_fitted = Some(false);
    /// build.set("Lite", Variation { is_fitted, ..Variation::default() });
    /// assert!(build.is_left_out_in(Some("Lite")));
    /// assert!(!build.is_left_out_in(None));
    /// ```
    pub fn set(&mut self, variant: &str, variation: Variation) {
        match variation.is_empty() {
            true => self.variants.remove(variant),
            false => self.variants.insert(variant.to_string(), variation),
        };
    }

    /// Whether it is left out in a variant, or with `None` in the design
    /// itself.
    pub fn is_left_out_in(&self, variant: Option<&str>) -> bool {
        let variation = variant.and_then(|name| self.variants.get(name));
        let is_fitted = variation.and_then(|variation| variation.is_fitted);
        is_fitted.map_or(self.is_left_out, |is_fitted| !is_fitted)
    }
}

impl PlacedSymbol {
    /// Its value in a variant, or with `None` in the design itself.
    pub fn value_in(&self, variant: Option<&str>) -> &str {
        let variation = variant.and_then(|name| self.build.variants.get(name));
        let value = variation.and_then(|variation| variation.value.as_ref());
        value.unwrap_or(&self.value)
    }

    /// Gives it a value in a variant, or with `None` in the design itself.
    ///
    /// # Examples
    ///
    /// ```
    /// use nova_core::PlacedSymbol;
    ///
    /// let mut symbol = PlacedSymbol::default();
    /// symbol.set_value_in(None, "10k");
    /// symbol.set_value_in(Some("Lite"), "4k7");
    /// assert_eq!(symbol.value_in(None), "10k");
    /// assert_eq!(symbol.value_in(Some("Lite")), "4k7");
    /// ```
    pub fn set_value_in(&mut self, variant: Option<&str>, value: &str) {
        let Some(variant) = variant else {
            self.value = value.to_string();
            return;
        };
        let mut variation = self.build.variants.remove(variant).unwrap_or_default();
        variation.value = (self.value != value).then(|| value.to_string());
        self.build.set(variant, variation);
    }

    /// The part as it is built in a variant, or with `None` as it is. With
    /// another value or another library symbol it is not the same part, so what
    /// the design says about this one in its [fields](Self::fields) does not
    /// hold for it: only what the variant says does.
    pub fn in_variant(&self, variant: Option<&str>) -> PlacedSymbol {
        let mut built = self.clone();
        let Some(name) = variant else {
            return built;
        };
        built.build.is_left_out = self.build.is_left_out_in(variant);
        let variation = std::mem::take(&mut built.build.variants).remove(name);
        let variation = variation.unwrap_or_default();
        built.value = variation.value.unwrap_or(built.value);
        built.lib = variation.lib.or(built.lib);
        if built.value != self.value || built.lib != self.lib {
            built.fields.clear();
        }
        built.fields.extend(variation.fields);
        built
    }
}

impl Schematic {
    /// The schematic as it is built in a variant, or with `None` as it is. Its
    /// symbols are then [as they are there](PlacedSymbol::in_variant), and what
    /// is left out there is left out.
    pub fn in_variant(&self, variant: Option<&str>) -> Cow<'_, Schematic> {
        if variant.is_none() {
            return Cow::Borrowed(self);
        }
        let mut built = self.clone();
        built.variants.clear();
        for symbol in built.symbols.values_mut() {
            *symbol = symbol.in_variant(variant);
        }
        for block in built.blocks.values_mut() {
            block.build.is_left_out = block.build.is_left_out_in(variant);
            block.build.variants.clear();
        }
        Cow::Owned(built)
    }
}

impl Project {
    /// The design as it is built in a variant, or with `None` as it is. See
    /// [`Schematic::in_variant`].
    pub fn in_variant(&self, variant: Option<&str>) -> Cow<'_, Project> {
        match self.schematic.in_variant(variant) {
            Cow::Borrowed(_) => Cow::Borrowed(self),
            Cow::Owned(schematic) => Cow::Owned(Project {
                id: self.id,
                name: self.name.clone(),
                schematic,
                board: self.board.clone(),
                libraries: self.libraries.clone(),
            }),
        }
    }
}

/// The commands that give a schematic these variants. Each comes with the name
/// of the one it is made from, if there is one: what is different in that one
/// is then different in it.
///
/// # Examples
///
/// ```
/// use nova_core::{Command, Schematic, Variant, variant_commands};
///
/// let lite = Variant { name: "Lite".into(), about: String::new() };
/// let commands = variant_commands(&Schematic::default(), &[(lite.clone(), None)]);
/// assert_eq!(commands, [Command::SetVariants(vec![lite])]);
/// ```
pub fn variant_commands(
    schematic: &Schematic,
    wanted: &[(Variant, Option<String>)],
) -> Vec<Command> {
    let list: Vec<Variant> = wanted.iter().map(|(variant, _)| variant.clone()).collect();
    let mut commands = Vec::new();
    if list != schematic.variants {
        commands.push(Command::SetVariants(list));
    }
    let changed = |build: &Build| {
        let variants = wanted.iter().filter_map(|(variant, was)| {
            let variation = build.variants.get(was.as_ref()?)?;
            Some((variant.name.clone(), variation.clone()))
        });
        let variants: BTreeMap<_, _> = variants.collect();
        (variants != build.variants).then_some(variants)
    };
    for (id, symbol) in &schematic.symbols {
        if let Some(variants) = changed(&symbol.build) {
            let mut symbol = symbol.clone();
            symbol.build.variants = variants;
            commands.push(Command::Replace(*id, Object::Symbol(symbol)));
        }
    }
    for (id, block) in &schematic.blocks {
        if let Some(variants) = changed(&block.build) {
            let mut block = block.clone();
            block.build.variants = variants;
            commands.push(Command::Replace(*id, Object::Block(block)));
        }
    }
    commands
}
