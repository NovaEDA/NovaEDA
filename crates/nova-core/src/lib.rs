//! The data of a Nova design and what can be done with it.
//!
//! This crate knows nothing about files or screens. `nova-parser` reads and
//! writes the files, and the editors show them.
//!
//! | Folder | What is in it |
//! |---|---|
//! | `model` | The project, its schematic and its board |
//! | `library` | Symbols, footprints and modules |
//! | `edit` | Commands that change a design, with undo and redo, and a pen |
//!
//! [`units`], [`reference`](mod@reference) and [`parallel`] are helpers that all
//! of them use. [`paper`] puts pages for printing together.
//!
//! [`whole()`] uses each sheet as often as blocks show it, and [`nets()`] says
//! what the schematic connects. [`check_design`] finds mistakes in a design,
//! [`erc()`] checks its electrical rules and [`annotate()`] numbers its parts, which
//! [`renumber()`] does by where they are on the board.
//! A [`Review`] leaves out what the design says is fine as it is.
//! [`bom()`] and [`positions()`] list them for those who buy and place them, and
//! [`PartBook`] says all that is known about each.
//! [`diff_schematics`] and [`merge_schematics`] compare designs and put the
//! changes of two people together. [`arrange()`] lines things up, and an
//! [`Array`] repeats them.

mod annotate;
mod arrange;
mod array;
mod bus;
mod check;
mod compare;
mod connect;
mod edit;
mod erc;
mod geometry;
mod library;
mod lists;
mod measure;
mod model;
mod nets;
mod pairs;
pub mod paper;
pub mod parallel;
pub mod reference;
mod renumber;
mod review;
mod slabs;
mod swap;
mod text;
pub mod units;
mod whole;

pub use annotate::{annotate, annotation_commands};
pub use arrange::{Alike, Arrangement, arrange};
pub use array::{Array, Shift};
pub use bus::bus_members;
pub use check::{Finding, FindingKind, check_board, check_design, check_libraries};
pub use compare::{
    Change, ChangeKind, Conflict, Merged, PropertyChange, diff_boards, diff_schematics,
    merge_boards, merge_schematics,
};
pub use connect::{Groups, PointIndex};
pub use edit::{Command, CommandError, History, Object, Pen, PenKind, Steps};
pub use erc::{erc, netlist_errors};
pub use geometry::{
    Align, Arc, Area, Contour, Corner, Ink, InkShape, Size, Text, arc_points, beside,
};
pub use library::{
    Direction, Entry, Field, Footprint, Group, Hole, Land, LandKind, LandShape, Link, LinkKind,
    Module, ModuleLibrary, Order, Pin, PinKind, PlaceError, SOLID_ENDINGS, Shape, SymbolInfo,
    SymbolLibrary, SymbolUnit, is_pin_number, next_pin_number,
};
pub use lists::{BomLine, PartBook, Position, bom, bom_as, left_out_parts, positions};
pub use measure::{distance, distance_to_line, is_inside, snap};
pub use model::{
    Analysis, BUILT_IN_COLUMNS, Barred, Block, BlockPin, Board, BomColumn, BomLayout, Build,
    Bundle, BundleNames, Bundles, Caption, CustomRule, Dimension, Drawing, Exception, FIRST_SHEET,
    FOOTPRINT, Fields, Frame, Hatch, Heading, Joint, Keepout, Kind, Label, LabelKind, Layer, Level,
    Levels, Libraries, Limits, MAKER, Making, Measure, NetClass, NoConnect, PART_NUMBER, Part,
    PlacedSymbol, PlacedUnit, Plain, Plane, Project, QUANTITY, Quantity, REFERENCES, Role, Rules,
    SYMBOL, Schematic, Sheet, Side, Simulation, Sizes, Sketch, Source, Span, Spice, Swaps,
    Teardrops, Thing, Track, VALUE, Variant, Variation, Via, Which, Wire, Zone, is_field_name,
    is_name_like, variant_commands,
};
pub use nets::{Net, NetPin, nets, nets_of};
pub use pairs::{pair_of, pairs};
pub use renumber::{Renumbering, Sweep, change_part, rename_parts, renumber};
pub use review::{Found, Review, erc_exception, names_on, review_design, review_erc};
pub use slabs::{slabs, slabs_while};
pub use swap::{Swap, SwapError, swap_pins};
pub use text::{free_file_name, text_width};
pub use units::Point;
pub use whole::{Place, Renaming, ShownUnit, Whole, id_in, number_copies, places, whole};

/// The identifier of an object in a design. It stays the same when the object
/// is moved or renamed.
pub type Id = uuid::Uuid;
