//! Looking at Gerber files and at files with places to drill.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Button, Color32, Role, ScrollArea, Sense, Vec2, WidgetInfo};
use nova_core::{Area, Layer, Point, Side, parallel};
use nova_layout::Film;
use nova_layout::fab::{Allowance, Plot, PlotKind, Sheet, read_plot_within, unpack};

use crate::app::{Action, NovaApp};
use crate::board::sheet_name;
use crate::canvas::{Areas, BOARD, Colors, View, paint_dark_grid, surface};
use crate::language::Texts;

/// The most bytes that files which are opened together may have.
const LARGEST: usize = 1 << 28;

/// The most files that are opened together.
const MOST_FILES: usize = 1_000;

/// How many sides of areas may be looked at to cut them.
const MOST_CUTTING: usize = 500_000_000;

/// What is said if there is more.
const TOO_LARGE: &str = "this is too large to be shown";

/// The grid behind the files, in nanometers.
const GRID: i64 = 1_000_000;

/// Files that are looked at.
#[derive(Debug)]
pub(crate) struct PlotPage {
    /// What is in them, the lowest first.
    plots: Vec<Shown>,
    view: View,
}

/// One file.
#[derive(Debug)]
struct Shown {
    name: String,
    kind: PlotKind,
    areas: Areas,
    /// The rectangle around all of it.
    bounds: Option<Area>,
    notes: Vec<String>,
    is_shown: bool,
}

/// What may be done for files that are opened together.
struct Allowances {
    /// For what they draw.
    drawing: Allowance,
    /// For cutting that into pieces that can be shown.
    cutting: Allowance,
}

impl Shown {
    fn new(name: String, plot: &Plot, texts: &Texts, allowances: &Allowances) -> Self {
        let mut notes = plot.notes.clone();
        let islands = plot.islands_within(&allowances.drawing);
        let islands = islands.unwrap_or_default();
        let goes_on = |much| allowances.cutting.spend(much);
        let areas = Areas::new_while(&islands, goes_on);
        let is_left_out = islands.is_empty() && !plot.pieces.is_empty();
        if is_left_out || areas.is_none() {
            notes.push(texts.plots.too_much.clone());
        }
        let points = islands.iter().flat_map(|island| &island.outline).copied();
        Shown {
            name,
            kind: plot.kind,
            bounds: Area::around(points),
            areas: areas.unwrap_or(Areas::EMPTY),
            notes,
            is_shown: true,
        }
    }
}

/// Which file is on top of which others: what is seen from the front is above.
fn rank(kind: PlotKind) -> (u8, u8) {
    let of = |side: Side, top: u8, bottom: u8| match side {
        Side::Top => (top, 0),
        Side::Bottom => (bottom, 0),
    };
    match kind {
        PlotKind::Sheet(Sheet::Paste(side)) => of(side, 9, 0),
        PlotKind::Sheet(Sheet::Ink(side)) => of(side, 8, 1),
        PlotKind::Sheet(Sheet::Mask(side)) => of(side, 7, 2),
        PlotKind::Sheet(Sheet::Copper(Layer::Bottom)) => (3, 0),
        PlotKind::Sheet(Sheet::Copper(Layer::Inner(number))) => (4, u8::MAX - number),
        PlotKind::Sheet(Sheet::Copper(Layer::Top)) => (6, 0),
        PlotKind::Other => (10, 0),
        PlotKind::Drill { .. } => (11, 0),
        PlotKind::Sheet(Sheet::Edge) => (12, 0),
    }
}

/// The color of a file, through which others are seen.
fn color(kind: PlotKind, colors: &Colors) -> Color32 {
    let strong = |color: Color32| color.gamma_multiply(0.8);
    let weak = |red, green, blue| Color32::from_rgb(red, green, blue).gamma_multiply(0.4);
    match kind {
        PlotKind::Sheet(Sheet::Copper(layer)) => strong(colors.mark(Film::Copper(layer), false)),
        PlotKind::Sheet(Sheet::Mask(Side::Top)) => weak(0xb0, 0x60, 0xe0),
        PlotKind::Sheet(Sheet::Mask(Side::Bottom)) => weak(0x30, 0xb0, 0xa0),
        PlotKind::Sheet(Sheet::Paste(Side::Top)) => weak(0xd0, 0xd0, 0xd0),
        PlotKind::Sheet(Sheet::Paste(Side::Bottom)) => weak(0x90, 0xa8, 0xc0),
        PlotKind::Sheet(Sheet::Ink(side)) => strong(colors.mark(Film::Ink(side), false)),
        PlotKind::Sheet(Sheet::Edge) => colors.mark(Film::Edge, false),
        PlotKind::Drill { is_plated, .. } => match is_plated {
            Some(false) => Color32::from_rgb(0xff, 0xa0, 0x40),
            _ => Color32::from_rgb(0xf0, 0xf0, 0xf0),
        },
        PlotKind::Other => strong(Color32::from_rgb(0x8f, 0xbf, 0x5a)),
    }
}

fn kind_name(kind: PlotKind, texts: &Texts) -> String {
    let words = &texts.plots;
    let (is_plated, span) = match kind {
        PlotKind::Sheet(sheet) => return sheet_name(sheet, texts),
        PlotKind::Other => return words.other.clone(),
        PlotKind::Drill { is_plated, span } => (is_plated, span),
    };
    let name = match is_plated {
        Some(true) => &words.plated,
        Some(false) => &words.unplated,
        None => &words.holes,
    };
    match span {
        Some((from, to)) => format!("{name} ({from}–{to})"),
        None => name.clone(),
    }
}

impl NovaApp {
    /// Opens Gerber files, files with places to drill, or folders and ZIP files
    /// with such files in them.
    pub fn open_plots(&mut self, paths: &[PathBuf]) {
        let mut files = Vec::new();
        for path in paths {
            if let Err(error) = read_files(path, &mut files) {
                self.report(format!("{}: {error}", path.display()));
                return;
            }
        }
        self.show_plots(files);
    }

    /// Shows files, given by their names and what is in them.
    pub(crate) fn show_plots(&mut self, files: Vec<(String, String)>) {
        let texts = &*self.texts;
        let allowances = Allowances {
            drawing: Allowance::default(),
            cutting: Allowance::new(MOST_CUTTING),
        };
        // Read and cut at once, as large ones take a while.
        let read = |(name, text): &(String, String)| {
            let plot = read_plot_within(name, text, &allowances.drawing);
            plot.map(|plot| Shown::new(name.clone(), &plot, texts, &allowances))
        };
        let read = parallel::map(&files, usize::MAX, read);
        let mut plots = Vec::new();
        let mut errors = Vec::new();
        for ((name, text), read) in files.iter().zip(read) {
            match read {
                Ok(plot) => plots.push(plot),
                // Lists and remarks are in the same folders.
                Err(_) if files.len() > 1 && !is_likely(name, text) => {}
                Err(error) => errors.push(format!("{name}: {error}")),
            }
        }
        if plots.is_empty() {
            errors.push(self.texts.plots.nothing.clone());
        }
        if !errors.is_empty() {
            self.report(errors.join("\n"));
        }
        if plots.is_empty() {
            return;
        }
        plots.sort_by(|a, b| (rank(a.kind), &a.name).cmp(&(rank(b.kind), &b.name)));
        let mut view = View::new(GRID / 4);
        view.fit_pending = true;
        self.cursor = None;
        self.scene = None;
        self.plots = Some(PlotPage { plots, view });
    }

    /// The names of the files that are shown, the lowest first.
    pub fn shown_plots(&self) -> Vec<&str> {
        let plots = self.plots.iter().flat_map(|page| &page.plots);
        let shown = plots.filter(|plot| plot.is_shown);
        shown.map(|plot| plot.name.as_str()).collect()
    }

    /// Does what was asked for to the files that are looked at. Returns
    /// `false` if there are none, or if it is about something else.
    pub(crate) fn perform_on_plots(&mut self, action: &Action) -> bool {
        let Some(page) = &mut self.plots else {
            return false;
        };
        match action {
            Action::New
            | Action::Open
            | Action::Import
            | Action::OpenPath(_)
            | Action::Save
            | Action::CloseProject
            | Action::Quit
            | Action::OpenPlots
            | Action::OpenPlotFolder => return false,
            Action::ZoomIn => page.view.zoom(1.25),
            Action::ZoomOut => page.view.zoom(0.8),
            Action::ZoomToFit => page.view.fit_pending = true,
            Action::ShowPlot(number, is_shown) => {
                if let Some(plot) = page.plots.get_mut(*number) {
                    plot.is_shown = *is_shown;
                }
            }
            Action::ShowPlots(is_shown) => {
                for plot in &mut page.plots {
                    plot.is_shown = *is_shown;
                }
            }
            Action::ShowOnlyPlot(number) => {
                let is_only = |(at, plot): (usize, &Shown)| plot.is_shown == (at == *number);
                let was_only = page.plots.iter().enumerate().all(is_only);
                for (at, plot) in page.plots.iter_mut().enumerate() {
                    plot.is_shown = was_only || at == *number;
                }
            }
            Action::ClosePage => {
                self.plots = None;
                self.cursor = None;
            }
            // The rest is about the design, which is out of sight.
            _ => {}
        }
        true
    }

    pub(crate) fn plot_panels(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        egui::Panel::top("actions").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let texts = &self.texts;
                for (name, action) in [
                    (&texts.buttons.close, Action::ClosePage),
                    (&texts.actions.fit, Action::ZoomToFit),
                    (&texts.plots.all, Action::ShowPlots(true)),
                    (&texts.plots.none, Action::ShowPlots(false)),
                ] {
                    if ui.button(name).clicked() {
                        actions.push(action);
                    }
                }
                self.measure_button(ui, actions);
            });
        });
        egui::Panel::bottom("status").show(ui, |ui| self.status(ui));
        egui::Panel::right("inspector")
            .default_size(300.0)
            .resizable(true)
            .show(ui, |ui| {
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    ui.heading(&self.texts.plots.title);
                    self.plot_list(ui, actions);
                });
            });
        egui::CentralPanel::no_frame().show(ui, |ui| self.plot_canvas(ui));
    }

    /// All files, the uppermost first.
    fn plot_list(&self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(page) = &self.plots else {
            return;
        };
        for (number, plot) in page.plots.iter().enumerate().rev() {
            ui.horizontal(|ui| {
                let mut is_shown = plot.is_shown;
                let shown = ui.checkbox(&mut is_shown, "");
                let title = self.texts.board.shown.replace("{name}", &plot.name);
                shown.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, is_shown, &title));
                if shown.changed() {
                    actions.push(Action::ShowPlot(number, is_shown));
                }
                let (patch, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                ui.painter()
                    .rect_filled(patch, 2.0, color(plot.kind, &self.settings.colors));
                ui.vertical(|ui| {
                    let line = ui.add(Button::selectable(false, &plot.name));
                    if line.on_hover_text(&self.texts.plots.only).clicked() {
                        actions.push(Action::ShowOnlyPlot(number));
                    }
                    ui.weak(kind_name(plot.kind, &self.texts));
                    for note in &plot.notes {
                        ui.colored_label(ui.visuals().warn_fg_color, note);
                    }
                });
            });
        }
    }

    fn plot_canvas(&mut self, ui: &mut egui::Ui) {
        let Some(page) = &mut self.plots else {
            return;
        };
        let bounds = || {
            let areas = page.plots.iter().filter_map(|plot| plot.bounds);
            let area = Area::around(areas.flat_map(|area| [area.from, area.to]));
            area.map(|area| (area.from, area.to))
        };
        let response = surface(ui, &self.texts.plots.title, &mut page.view, bounds);
        let view = &page.view;
        self.cursor = response.hover_pos().map(|position| {
            // As it is in the files, where `y` grows upward.
            let at = view.to_sheet(position);
            Point { x: at.x, y: -at.y }
        });
        let painter = ui.painter_at(response.rect);
        painter.rect_filled(response.rect, 0.0, BOARD);
        paint_dark_grid(&painter, view, GRID);
        for plot in page.plots.iter_mut().filter(|plot| plot.is_shown) {
            plot.areas
                .paint(&painter, view, color(plot.kind, &self.settings.colors));
        }
        if let Some(ruler) = &mut self.ruler {
            let view = page.view;
            let cursor = ruler.follow(ui, &response, &view, |at| at);
            self.paint_ruler(ui, &response, &view, cursor);
        }
    }
}

/// Whether a file is meant to be one that can be looked at.
fn is_likely(name: &str, text: &str) -> bool {
    let end = name.rsplit_once('.').map_or("", |(_, end)| end);
    let end = end.to_ascii_lowercase();
    let is_known = matches!(&*end, "gbr" | "ger" | "drl" | "xln" | "gko" | "gm1");
    is_known || text.contains("%FS") || text.lines().any(|line| line.trim() == "M48")
}

/// Reads a file, what is in a ZIP file, or the files of a folder.
fn read_files(path: &Path, files: &mut Vec<(String, String)>) -> Result<(), String> {
    let read = |path: &Path| -> Result<Vec<u8>, String> {
        let about = std::fs::metadata(path).map_err(|error| error.to_string())?;
        if about.len() > LARGEST as u64 {
            return Err(TOO_LARGE.to_string());
        }
        std::fs::read(path).map_err(|error| error.to_string())
    };
    let name = |path: &Path| {
        let name = path.file_name().unwrap_or_default();
        name.to_string_lossy().into_owned()
    };
    let mut total: usize = files.iter().map(|(_, text)| text.len()).sum();
    let mut add = |name: String, bytes: Vec<u8>| {
        total += bytes.len();
        if total > LARGEST || files.len() >= MOST_FILES {
            return Err(TOO_LARGE.to_string());
        }
        let text = match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(error) => String::from_utf8_lossy(error.as_bytes()).into_owned(),
        };
        files.push((name, text));
        Ok(())
    };
    if path.is_dir() {
        let entries = std::fs::read_dir(path).map_err(|error| error.to_string())?;
        let paths = entries.filter_map(|entry| Some(entry.ok()?.path()));
        let mut paths: Vec<PathBuf> = paths.filter(|path| path.is_file()).collect();
        paths.sort();
        for path in paths {
            // What cannot be read there may be anything.
            if let Ok(bytes) = read(&path) {
                add(name(&path), bytes)?;
            }
        }
        return Ok(());
    }
    let bytes = read(path)?;
    if !bytes.starts_with(b"PK") {
        return add(name(path), bytes);
    }
    let packed = unpack(&bytes).map_err(|error| error.to_string())?;
    packed
        .into_iter()
        .try_for_each(|(name, bytes)| add(name, bytes))
}
