//! The popup for a drawing of another program: what it is to be here, how
//! large, and where.

use std::path::Path;
use std::sync::Arc;

use eframe::egui::{self, Grid, Key, ScrollArea, TextEdit};
use nova_core::units::format_mm;
use nova_core::{Area, Contour, Layer, Plane, Point, Side};
use nova_parser::import::artwork::{Artwork, Placing, read_artwork};

use super::{pick, read_length};
use crate::app::{Dialog, NovaApp, Window};
use crate::language::{ArtworkTexts, Texts};
use crate::popup::popup;

/// How high the lists of the layers and of the notes can get.
const HIGHEST: f32 = 130.0;

/// How wide the lists to choose from are.
const WIDTH: f32 = 190.0;

/// What a drawing becomes.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Becomes {
    Drawn(Plane),
    /// The outline of the board and what is cut out of it.
    Edge,
    /// Something on a sheet.
    Sketch,
}

impl Becomes {
    const ON_BOARD: [Becomes; 6] = [
        Becomes::Drawn(Plane::Ink(Side::Top)),
        Becomes::Drawn(Plane::Ink(Side::Bottom)),
        Becomes::Drawn(Plane::Copper(Layer::Top)),
        Becomes::Drawn(Plane::Copper(Layer::Bottom)),
        Becomes::Drawn(Plane::Note),
        Becomes::Edge,
    ];

    fn name(self, words: &ArtworkTexts) -> &str {
        match self {
            Becomes::Drawn(Plane::Ink(Side::Top)) => &words.front_print,
            Becomes::Drawn(Plane::Ink(Side::Bottom)) => &words.back_print,
            Becomes::Drawn(Plane::Copper(Layer::Bottom)) => &words.back_copper,
            Becomes::Drawn(Plane::Copper(_)) => &words.front_copper,
            Becomes::Drawn(Plane::Note) => &words.note,
            Becomes::Edge => &words.outline,
            Becomes::Sketch => "",
        }
    }

    /// Whether it is seen from the other side of the board.
    fn is_behind(self) -> bool {
        matches!(
            self,
            Becomes::Drawn(Plane::Ink(Side::Bottom) | Plane::Copper(Layer::Bottom))
        )
    }
}

/// Where a drawing is put.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Spot {
    /// In the middle of what is in sight.
    InSight,
    /// Where it is in its file.
    AsInFile,
    /// With its top left where it is typed.
    Typed,
}

impl Spot {
    const ALL: [Spot; 3] = [Spot::InSight, Spot::AsInFile, Spot::Typed];

    fn name(self, words: &ArtworkTexts) -> &str {
        match self {
            Spot::InSight => &words.in_sight,
            Spot::AsInFile => &words.as_in_file,
            Spot::Typed => &words.top_left_at,
        }
    }
}

/// A drawing before it is placed, and how that is typed.
#[derive(Debug)]
pub(crate) struct Bringing {
    /// The name of its file without the ending.
    name: String,
    artwork: Artwork,
    /// Its width and height in its file, without the layers that are left out.
    own: (f64, f64),
    becomes: Becomes,
    /// How many times as large it is as in its file.
    scale: f64,
    width: String,
    placing: Placing,
    pen: String,
    spot: Spot,
    x: String,
    y: String,
    error: Option<String>,
}

/// How asking went on.
#[derive(Debug, PartialEq)]
enum Answer {
    /// The popup stays.
    Open,
    /// It was given up.
    Nothing,
    /// It is to be placed.
    So,
}

impl Bringing {
    fn new(name: String, artwork: Artwork, becomes: Becomes, corner: Point) -> Self {
        let mut bringing = Bringing {
            name,
            own: artwork.size(),
            artwork,
            becomes,
            scale: 1.0,
            width: String::new(),
            placing: Placing::default(),
            pen: format_mm(Placing::default().pen),
            spot: Spot::InSight,
            x: format_mm(corner.x),
            y: format_mm(corner.y),
            error: None,
        };
        bringing.write_width();
        bringing
    }

    /// Its width and height in millimeters as it is to be placed.
    fn size(&self) -> (f64, f64) {
        (self.own.0 * self.scale, self.own.1 * self.scale)
    }

    fn write_width(&mut self) {
        self.width = format_mm((self.size().0 * 1e6).round() as i64);
    }

    /// Takes the width that was typed, if it is one.
    fn read_width(&mut self, texts: &Texts) -> Result<(), String> {
        let wanted = read_length(&self.width, texts)? as f64 / 1e6;
        let (now, _) = self.own;
        if wanted <= 0.0 {
            return Err(texts.artwork.no_size.clone());
        }
        // A width that was not changed is only rounded.
        if now > 0.0 && (wanted - now * self.scale).abs() > 1e-6 {
            self.scale = wanted / now;
        }
        Ok(())
    }

    /// How it is placed, if `middle` is the middle of what is in sight.
    fn placing(&mut self, middle: Point, texts: &Texts) -> Result<Placing, String> {
        self.read_width(texts)?;
        let half = |side: f64| (side * 1e6 / 2.0).round() as i64;
        let (width, height) = self.size();
        let at = match self.spot {
            Spot::AsInFile => None,
            Spot::InSight => Some(Point {
                x: middle.x.saturating_sub(half(width)),
                y: middle.y.saturating_sub(half(height)),
            }),
            Spot::Typed => Some(Point {
                x: read_length(&self.x, texts)?,
                y: read_length(&self.y, texts)?,
            }),
        };
        let pen = read_length(&self.pen, texts)?;
        if pen <= 0 {
            return Err(texts.artwork.no_size.clone());
        }
        Ok(Placing {
            scale: self.scale,
            at,
            is_mirrored: self.becomes.is_behind(),
            pen,
            fill: self.placing.fill && self.becomes != Becomes::Edge,
            without: self.placing.without.clone(),
        })
    }

    fn show(&mut self, ctx: &egui::Context, texts: &Texts) -> Answer {
        let words = &texts.artwork;
        let shown = popup(ctx, "artwork", |ui| {
            ui.set_width(360.0);
            ui.heading(words.placing.replace("{name}", &self.name));
            ui.add_space(4.0);
            Grid::new("artwork")
                .num_columns(2)
                .show(ui, |ui| self.fields(ui, texts));
            if self.becomes == Becomes::Edge {
                ui.weak(&words.takes_place);
            } else if !self.artwork.is_filled() {
                ui.checkbox(&mut self.placing.fill, &words.fill);
            }
            self.list_layers(ui, words);
            if !self.artwork.notes.is_empty() {
                ui.separator();
                let list = ScrollArea::vertical().id_salt("notes").max_height(HIGHEST);
                list.show(ui, |ui| {
                    for note in &self.artwork.notes {
                        ui.weak(note);
                    }
                });
            }
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.separator();
            ui.horizontal(|ui| {
                let so = ui.button(&words.place).clicked();
                (so, ui.button(&texts.buttons.cancel).clicked())
            })
            .inner
        });
        let is_pressed = |key| ctx.input(|input| input.key_pressed(key));
        match shown.inner {
            (true, _) => Answer::So,
            (_, true) => Answer::Nothing,
            _ if is_pressed(Key::Escape) => Answer::Nothing,
            _ if is_pressed(Key::Enter) => Answer::So,
            _ => Answer::Open,
        }
    }

    fn fields(&mut self, ui: &mut egui::Ui, texts: &Texts) {
        let words = &texts.artwork;
        if self.becomes != Becomes::Sketch {
            let kinds = Becomes::ON_BOARD;
            let title = ui.label(&words.becomes).id;
            pick(ui, title, WIDTH, &mut self.becomes, &kinds, |one| {
                one.name(words)
            });
            ui.end_row();
        }
        if field(ui, &words.width, &mut self.width) && self.read_width(texts).is_ok() {
            self.error = None;
        }
        ui.label("");
        let (width, height) = self.size();
        let size = words.size.replace("{width}", &format!("{width:.2}"));
        ui.weak(size.replace("{height}", &format!("{height:.2}")));
        ui.end_row();
        if self.becomes != Becomes::Edge {
            field(ui, &words.pen, &mut self.pen);
        }
        let spots = Spot::ALL;
        let title = ui.label(&words.spot).id;
        pick(ui, title, WIDTH, &mut self.spot, &spots, |one| {
            one.name(words)
        });
        ui.end_row();
        if self.spot == Spot::Typed {
            field(ui, "x", &mut self.x);
            field(ui, "y", &mut self.y);
        }
    }

    /// Which layers of the file are taken, if there are several.
    fn list_layers(&mut self, ui: &mut egui::Ui, words: &ArtworkTexts) {
        if self.artwork.layers.len() < 2 {
            return;
        }
        ui.separator();
        ui.label(&words.layers);
        let mut is_changed = false;
        let list = ScrollArea::vertical().id_salt("layers").max_height(HIGHEST);
        list.show(ui, |ui| {
            for (number, layer) in self.artwork.layers.iter().enumerate() {
                let mut is_taken = !self.placing.without.contains(&number);
                if ui.checkbox(&mut is_taken, layer).changed() {
                    is_changed = true;
                    match is_taken {
                        true => self.placing.without.remove(&number),
                        false => self.placing.without.insert(number),
                    };
                }
            }
        });
        if is_changed {
            self.error = None;
            self.own = self.artwork.size_without(&self.placing.without);
            self.write_width();
        }
    }
}

/// A line of text with its title. Returns whether it was changed.
fn field(ui: &mut egui::Ui, title: &str, text: &mut String) -> bool {
    let title = ui.label(title).id;
    let edit = ui.add(TextEdit::singleline(text).desired_width(WIDTH));
    ui.end_row();
    edit.labelled_by(title).changed()
}

impl NovaApp {
    /// Reads a drawing of another program and asks how it is to be placed on
    /// the board or the sheet in sight.
    pub fn bring_in(&mut self, file: &Path) {
        self.commit_fields();
        let is_on_board = self.window == Window::Board;
        let board = self.editor().map(|editor| &editor.project().board);
        let Some(board) = board else {
            return;
        };
        let outline = board.outline.as_ref().map(Contour::points);
        let outline = outline.and_then(Area::around);
        let corner = outline.filter(|_| is_on_board).unwrap_or_default().from;
        let becomes = match is_on_board {
            true => Becomes::ON_BOARD[0],
            false => Becomes::Sketch,
        };
        match read_artwork(file) {
            Ok(artwork) => {
                let name = file.file_stem().unwrap_or_default().to_string_lossy();
                let bringing = Bringing::new(name.into_owned(), artwork, becomes, corner);
                self.here.dialog = Some(Dialog::Artwork(Box::new(bringing)));
            }
            Err(error) => self.report(error.to_string()),
        }
    }

    /// Shows the popup that asks how a drawing is placed, and places it.
    pub(super) fn artwork_dialog(&mut self, ctx: &egui::Context, mut bringing: Box<Bringing>) {
        let texts = Arc::clone(&self.texts);
        match bringing.show(ctx, &texts) {
            Answer::Open => {}
            Answer::Nothing => return,
            Answer::So => match self.place_artwork(&mut bringing, &texts) {
                Ok(()) => return,
                Err(error) => bringing.error = Some(error),
            },
        }
        self.here.dialog = Some(Dialog::Artwork(bringing));
    }

    fn place_artwork(&mut self, bringing: &mut Bringing, texts: &Texts) -> Result<(), String> {
        let middle = match bringing.becomes {
            Becomes::Sketch => self.view.middle(),
            _ => self.board_middle(),
        };
        let placing = bringing.placing(middle, texts)?;
        let name = &bringing.name;
        match bringing.becomes {
            Becomes::Sketch => {
                let inks = bringing.artwork.inks(&placing)?;
                let Some(editor) = self.editor_mut() else {
                    return Ok(());
                };
                let placed = editor.place_artwork(inks, name);
                placed.map_err(|error| error.to_string())?;
                self.bring_selected();
                Ok(())
            }
            Becomes::Drawn(plane) => {
                let inks = bringing.artwork.inks(&placing)?;
                self.place_on_board(|board, project| {
                    board.place_artwork(project, inks, plane, name)
                })
            }
            Becomes::Edge => {
                let contours = bringing.artwork.contours(&placing)?;
                self.place_on_board(|board, project| board.take_edges(project, contours))
            }
        }
    }
}
