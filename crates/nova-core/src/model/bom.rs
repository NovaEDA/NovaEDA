//! How the bill of materials of a design is laid out.

/// The references of the parts in a line, as the name of a column.
pub const REFERENCES: &str = "References";
/// How many parts there are in a line, as the name of a column.
pub const QUANTITY: &str = "Quantity";
/// The value of a part, as the name of a column.
pub const VALUE: &str = "Value";
/// The footprint of a part, as the name of a column.
pub const FOOTPRINT: &str = "Footprint";
/// The library symbol of a part, as the name of a column.
pub const SYMBOL: &str = "Symbol";

/// Who makes a part, as the name of a [field](super::PlacedSymbol::fields).
/// Libraries say it in their [`Order`](crate::Order).
pub const MAKER: &str = "Manufacturer";
/// Under what a part is ordered from its maker, as the name of a field.
/// Libraries say it in their [`Order`](crate::Order) too.
pub const PART_NUMBER: &str = "Part number";

/// The columns that every bill of materials can have. The names of all others
/// are those of [fields](super::PlacedSymbol::fields), which cannot be called
/// the same.
pub const BUILT_IN_COLUMNS: [&str; 5] = [REFERENCES, QUANTITY, VALUE, FOOTPRINT, SYMBOL];

/// Whether a field can have this name.
pub fn is_field_name(name: &str) -> bool {
    !name.trim().is_empty() && !BUILT_IN_COLUMNS.contains(&name)
}

/// A column of the bill of materials.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BomColumn {
    /// What it shows: one of the [`BUILT_IN_COLUMNS`] or the name of a field.
    pub name: String,
    /// What is written above it, or nothing for its name.
    pub title: String,
}

impl BomColumn {
    /// A column with its name above it.
    pub fn new(name: impl Into<String>) -> Self {
        BomColumn {
            name: name.into(),
            title: String::new(),
        }
    }

    /// What is written above it.
    pub fn title(&self) -> &str {
        match self.title.as_str() {
            "" => &self.name,
            title => title,
        }
    }
}

/// Which columns the bill of materials has, and which parts share a line.
///
/// # Examples
///
/// ```
/// use nova_core::BomLayout;
///
/// let layout = BomLayout::default();
/// assert_eq!(layout.columns[0].title(), "References");
/// assert!(layout.group_by.contains(&"Value".to_string()));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BomLayout {
    /// The columns from left to right.
    pub columns: Vec<BomColumn>,
    /// What all parts of a line have in common, by the names that columns can
    /// have. If there is nothing, each part has a line of its own.
    pub group_by: Vec<String>,
}

impl Default for BomLayout {
    fn default() -> Self {
        let names = BUILT_IN_COLUMNS.into_iter().chain([MAKER, PART_NUMBER]);
        let common = [VALUE, FOOTPRINT, SYMBOL, MAKER, PART_NUMBER];
        BomLayout {
            columns: names.map(BomColumn::new).collect(),
            group_by: common.map(str::to_string).to_vec(),
        }
    }
}
