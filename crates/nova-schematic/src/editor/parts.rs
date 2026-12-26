//! What is written about parts, of many at once.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use nova_core::{
    BomLayout, Command, Fields, Id, Object, PartBook, PlacedSymbol, is_field_name, whole,
};

use super::variants::{change, put_value};
use super::{EditError, Editor};

/// What is written about a part, whether the design says it or a library.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PartTexts {
    /// Its value.
    pub value: String,
    /// Its footprint, or nothing.
    pub footprint: String,
    /// What else is known about it, by name.
    pub fields: Fields,
}

impl PartTexts {
    fn of(symbol: &PlacedSymbol, book: &mut PartBook) -> Self {
        PartTexts {
            value: symbol.value.clone(),
            footprint: book.footprint(symbol).unwrap_or_default(),
            fields: book.fields(symbol),
        }
    }
}

impl Editor {
    /// What is written about all parts of the design in the variant that is
    /// shown.
    pub fn part_texts(&self) -> BTreeMap<Id, PartTexts> {
        let mut book = PartBook::new(&self.project.libraries);
        let symbols = self.project.schematic.symbols.iter();
        let texts = symbols.map(|(id, symbol)| {
            let shown = symbol.in_variant(self.variant());
            (*id, PartTexts::of(&shown, &mut book))
        });
        texts.collect()
    }

    /// What is written about one part of the design in the variant that is
    /// shown, by its symbol or a further unit. `None` if there is no such part.
    pub fn texts_of(&self, id: Id) -> Option<PartTexts> {
        let symbol = &self.project.schematic.symbols[&self.symbol_of(id)?];
        let mut book = PartBook::new(&self.project.libraries);
        Some(PartTexts::of(&symbol.in_variant(self.variant()), &mut book))
    }

    /// The references that each part of the design has: one, or if blocks show
    /// its sheet one for every time that it is there.
    pub fn part_references(&self) -> BTreeMap<Id, Vec<String>> {
        let whole = whole(&self.project.schematic);
        let mut references: BTreeMap<Id, Vec<String>> = BTreeMap::new();
        for (id, symbol) in &whole.schematic.symbols {
            let all = references.entry(whole.origin(*id)).or_default();
            all.push(symbol.reference.clone());
        }
        references
    }

    /// Writes this about these parts as one step. In a variant that is shown,
    /// values and fields are changed for that one only. What a library says is
    /// not written into the design. IDs of something else are left out.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::FieldName`] if a field cannot be called so, and
    /// [`EditError::Command`] if a symbol cannot be changed.
    pub fn set_part_texts(
        &mut self,
        wanted: impl IntoIterator<Item = (Id, PartTexts)>,
    ) -> Result<(), EditError> {
        let mut book = PartBook::new(&self.project.libraries);
        let mut names = Vec::new();
        let mut commands = Vec::new();
        for (id, wanted) in wanted {
            let Some(symbol_id) = self.symbol_of(id) else {
                continue;
            };
            let symbol = &self.project.schematic.symbols[&symbol_id];
            let shown = symbol.in_variant(self.variant());
            let known = PartTexts::of(&shown, &mut book);
            let mut new = symbol.clone();
            if wanted.value != known.value {
                put_value(&mut new, self.variant(), &wanted.value);
            }
            if wanted.footprint.trim() != known.footprint {
                let own = PlacedSymbol {
                    footprint: None,
                    ..symbol.clone()
                };
                let usual = book.footprint(&own).unwrap_or_default();
                let footprint = wanted.footprint.trim();
                let is_own = !footprint.is_empty() && footprint != usual;
                new.footprint = is_own.then(|| footprint.to_string());
            }
            put_fields(&mut new, self.variant(), &wanted.fields, &mut book)?;
            if new != *symbol {
                let shown = self.part(id).unwrap_or(symbol);
                names.push(shown.reference.clone());
                commands.push(Command::Replace(symbol_id, Object::Symbol(new)));
            }
        }
        let step = match &names[..] {
            [] => return Ok(()),
            [name] => format!("Change properties of {name}"),
            names => format!("Change properties of {} parts", names.len()),
        };
        self.execute(self.step_in_variant(step), commands)
    }

    /// Says this about a part, and nothing else, as
    /// [`Editor::set_part_texts`] does.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Editor::set_part_texts`], and
    /// [`EditError::Missing`] if there is no such symbol.
    pub fn set_fields(&mut self, id: Id, fields: Fields) -> Result<(), EditError> {
        let texts = PartTexts {
            fields,
            ..self.texts_of(id).ok_or(EditError::Missing)?
        };
        self.set_part_texts([(id, texts)])
    }

    /// Lays out the bill of materials.
    ///
    /// # Errors
    ///
    /// Returns [`EditError::EmptyName`] if it is not said what a column shows,
    /// and [`EditError::ColumnName`] if two show the same.
    pub fn set_bom(&mut self, layout: BomLayout) -> Result<(), EditError> {
        let mut names = HashSet::new();
        for column in &layout.columns {
            if column.name.trim().is_empty() {
                return Err(EditError::EmptyName);
            }
            if !names.insert(&column.name) {
                return Err(EditError::ColumnName(column.name.clone()));
            }
        }
        let step = "Change the bill of materials";
        self.execute(step, vec![Command::SetBom(layout)])
    }
}

/// Says this about a symbol in a variant, or with `None` in the design itself.
/// Only what is not known without that is written.
fn put_fields(
    symbol: &mut PlacedSymbol,
    variant: Option<&str>,
    wanted: &Fields,
    book: &mut PartBook,
) -> Result<(), EditError> {
    let known = book.fields(&symbol.in_variant(variant));
    let mut plain = symbol.clone();
    match variant {
        None => plain.fields.clear(),
        Some(variant) => change(&mut plain.build, variant, |own| own.fields.clear()),
    }
    let usual = book.fields(&plain.in_variant(variant));
    let text = |fields: &Fields, name: &str| -> String {
        fields.get(name).map_or("", |text| text.trim()).to_string()
    };
    let mut own = match variant {
        None => std::mem::take(&mut symbol.fields),
        Some(variant) => {
            let own = symbol.build.variants.get(variant);
            own.map_or_default(|own| own.fields.clone())
        }
    };
    for name in known.keys().chain(wanted.keys()).collect::<BTreeSet<_>>() {
        let new = text(wanted, name);
        if new == text(&known, name) {
            continue;
        }
        if !is_field_name(name) {
            return Err(EditError::FieldName(name.clone()));
        }
        match new == text(&usual, name) {
            true => own.remove(name),
            false => own.insert(name.clone(), new),
        };
    }
    match variant {
        None => symbol.fields = own,
        Some(variant) => change(&mut symbol.build, variant, |variation| {
            variation.fields = own;
        }),
    }
    Ok(())
}
