//! The files of the sheets, and which sheets are in others.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use nova_core::{Block, BlockPin, Build, FIRST_SHEET, Id, Size};

use super::{MOST_SHEETS, Reader, Use, Way};
use crate::import::build::page::Page;
use crate::import::build::{clean, point, unused};
use crate::import::kicad::board::id_of;
use crate::import::kicad::buses::Buses;
use crate::import::kicad::names::{net_name, scoped};
use crate::import::kicad::symbols::add_properties;
use crate::import::kicad::{children, find, is_yes, pair};
use crate::import::{ImportError, read as read_file};
use crate::parser::sexpr::{self, Node, ParseError};
use crate::utils::path::is_absolute_link;

/// A file with a sheet.
struct SheetFile {
    file: PathBuf,
    text: String,
    /// The sheets in it: the ID in KiCad, the index of the file, and the block.
    inner: Vec<(String, usize, Id, Block)>,
    uses: Vec<Use>,
}

impl Reader<'_> {
    /// Reads each sheet once, with blocks for the sheets in it. If that cannot
    /// be, it stops and changes the way.
    pub(super) fn blocks(&mut self, file: &Path) -> Result<(), ImportError> {
        let mut files = self.files(file)?;
        let order = self.find_uses(&mut files)?;
        let mut numbers = vec![0; files.len()];
        for (number, index) in order.iter().enumerate() {
            numbers[*index] = number;
        }
        for index in order {
            let SheetFile {
                file,
                text,
                inner,
                uses,
            } = &mut files[index];
            let name = file.file_stem().unwrap_or_default().to_string_lossy();
            let page = Page {
                name: match index {
                    0 => String::new(),
                    _ => clean(&name),
                },
                blocks: (inner.drain(..))
                    .map(|(_, shown, id, block)| (id, numbers[shown], block))
                    .collect(),
                ..Page::default()
            };
            let text = std::mem::take(text);
            (self.page(&text, uses, "", page)).map_err(|error| ImportError::new(&*file, error))?;
            if self.way == Way::Apart {
                break;
            }
        }
        Ok(())
    }

    /// Reads the files of all sheets, each once, and which are in each.
    fn files(&mut self, first: &Path) -> Result<Vec<SheetFile>, ImportError> {
        let mut known: HashMap<PathBuf, usize> = HashMap::new();
        let mut waiting = vec![first.to_path_buf()];
        let same = |file: &Path| std::fs::canonicalize(file).unwrap_or_else(|_| file.into());
        known.insert(same(first), 0);
        let mut files: Vec<SheetFile> = Vec::new();
        while files.len() < waiting.len() {
            let file = waiting[files.len()].clone();
            let fail = |error: ParseError| ImportError::new(&file, error);
            self.look_where(&same(&file), &file);
            let text = read_file(&file)?;
            let mut inner = Vec::new();
            let folder = file.parent().unwrap_or(Path::new(""));
            for (sheet, block) in self.blocks_in(&text).map_err(fail)? {
                let other = folder.join(sheet.file);
                let count = waiting.len();
                let index = *known.entry(same(&other)).or_insert(count);
                if index == count {
                    waiting.push(other);
                }
                let id = self.ids.take(Some(&sheet.id));
                inner.push((sheet.id, index, id, block));
            }
            if waiting.len() > MOST_SHEETS {
                let message = format!("more than {MOST_SHEETS} sheets");
                return Err(ImportError::new(&file, message));
            }
            files.push(SheetFile {
                file,
                text,
                inner,
                uses: Vec::new(),
            });
        }
        Ok(files)
    }

    /// The sheets that are in a sheet, and what they are drawn as.
    fn blocks_in(&mut self, text: &str) -> Result<Vec<(Inner, Block)>, ParseError> {
        let root = sexpr::parse(text)?;
        let items = self.items_of(&root)?;
        let buses = Buses::new(items, true);
        let mut names = HashSet::new();
        let mut found = Vec::new();
        for (node, items) in children(items, "sheet") {
            let sheet = inner_sheet(node, items, "", &mut names)?;
            (self.room.take_texts([sheet.scope.as_str(), &sheet.id]))
                .map_err(|why| node.error(why))?;
            let mut pins = Vec::new();
            for (node, items) in children(items, "pin") {
                let name = net_name(node, items)?;
                let name = buses.plain(&name, &mut self.room);
                let at = point(pair(node, items, "at")?);
                let name = name.map_err(|why| node.error(why))?;
                pins.extend(name.map(|name| BlockPin { name, at }));
            }
            let projects = find(items, "instances").unwrap_or_default();
            let paths = children(projects, "project");
            let own = paths.flat_map(|(_, rest)| children(rest, "path")).next();
            let own = own.map(|(_, rest)| rest).unwrap_or_default();
            let variants = self.variations(own).map_err(|why| node.error(why))?;
            // A block without a size could not be seen.
            let least = |length: i64| length.max(100_000);
            let size = point(pair(node, items, "size")?);
            let block = Block {
                sheet: FIRST_SHEET,
                file: String::new(),
                name: sheet.scope.clone(),
                at: point(pair(node, items, "at")?),
                size: Size {
                    width: least(size.x),
                    height: least(size.y),
                },
                pins,
                references: Default::default(),
                build: Build {
                    is_left_out: sheet.is_left_out,
                    variants,
                },
            };
            found.push((sheet, block));
        }
        Ok(found)
    }

    /// Finds the uses of each sheet. Returns the sheets in the order in which
    /// they come.
    fn find_uses(&mut self, files: &mut [SheetFile]) -> Result<Vec<usize>, ImportError> {
        let mut order = Vec::new();
        let mut waiting = vec![(0, Use::default())];
        let mut open: Vec<usize> = Vec::new();
        let mut count = 0;
        while let Some((index, place)) = waiting.pop() {
            open.truncate(place.blocks.len());
            let fail = |message: &str| ImportError::new(&files[index].file, message);
            if open.contains(&index) {
                return Err(fail("this sheet is inside itself"));
            }
            if count == MOST_SHEETS {
                return Err(fail(&format!("more than {MOST_SHEETS} sheets")));
            }
            count += 1;
            open.push(index);
            for (id_text, shown, id, _) in files[index].inner.iter().rev() {
                let length = place.path.len() + id_text.len() + 16 * (place.blocks.len() + 1);
                self.room.take(1, length).map_err(fail)?;
                let inner = Use {
                    path: format!("{}/{id_text}", place.path),
                    blocks: place.blocks.iter().copied().chain([*id]).collect(),
                };
                waiting.push((*shown, inner));
            }
            if files[index].uses.is_empty() {
                order.push(index);
            }
            files[index].uses.push(place);
        }
        Ok(order)
    }

    /// Reads one use of a sheet and the sheets in it. `path` is made of the
    /// IDs of the sheets it is in, and `scope` of their names.
    pub(super) fn sheet(
        &mut self,
        file: &Path,
        path: &str,
        scope: &str,
    ) -> Result<(), ImportError> {
        let fail = |message: String| ImportError::new(file, message);
        let same = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
        if self.open.contains(&same) {
            return Err(fail("this sheet is inside itself".into()));
        }
        if self.pages.len() == MOST_SHEETS {
            return Err(fail(format!("more than {MOST_SHEETS} sheets")));
        }
        self.look_where(&same, file);
        let text = read_file(file)?;
        if !self.read.insert(same.clone()) {
            // It is there once more, with everything on it.
            (self.room.take(1, text.len())).map_err(|why| ImportError::new(file, why))?;
        }
        self.open.push(same);
        let own = Use {
            path: path.to_string(),
            blocks: Vec::new(),
        };
        let page = Page {
            name: scope.to_string(),
            ..Page::default()
        };
        let inner = self
            .page(&text, &[own], scope, page)
            .map_err(|error| ImportError::new(file, error))?;
        drop(text);
        let folder = file.parent().unwrap_or(Path::new(""));
        for sheet in inner {
            let path = format!("{path}/{}", sheet.id);
            let before = self.is_left_out;
            self.is_left_out |= sheet.is_left_out;
            self.sheet(&folder.join(sheet.file), &path, &sheet.scope)?;
            self.is_left_out = before;
        }
        self.open.pop();
        Ok(())
    }
}

/// A sheet in a sheet.
pub(super) struct Inner {
    id: String,
    file: String,
    pub(super) scope: String,
    /// Whether nothing in it is fitted.
    is_left_out: bool,
}

pub(super) fn inner_sheet(
    node: &Node,
    items: &[Node],
    scope: &str,
    names: &mut HashSet<String>,
) -> Result<Inner, ParseError> {
    let mut properties = Vec::new();
    add_properties(&mut properties, items);
    let property = |wanted: [&str; 2]| {
        (properties.iter())
            .find(|(name, _)| wanted.contains(name))
            .map(|(_, value)| *value)
    };
    // KiCad 6 has a space in these names.
    let file = property(["Sheetfile", "Sheet file"]);
    let file = file.ok_or_else(|| node.error("a sheet needs the name of its file"))?;
    if !file.ends_with(".kicad_sch") {
        return Err(node.error(format!("{file:?} is not the name of a KiCad schematic")));
    }
    if is_absolute_link(file) {
        let message =
            "the path of a sheet must not be absolute, but relative to the sheet it is in";
        return Err(node.error(format!("{message}: {file:?}")));
    }
    let name = property(["Sheetname", "Sheet name"]).unwrap_or_default();
    let name = unused(names, &clean(name).replace('/', "_"));
    Ok(Inner {
        id: id_of(items).unwrap_or_default().to_string(),
        file: file.to_string(),
        scope: scoped(scope, &name),
        is_left_out: is_yes(items, "dnp"),
    })
}
