//! Looking at the board in three dimensions.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use eframe::egui::emath::GuiRounding;
use eframe::egui::{
    self, Align2, Color32, FontId, PointerButton, Pos2, Rect, Role, ScrollArea, Sense, TextureId,
    Vec2, WidgetInfo,
};
use eframe::egui_wgpu::RenderState;
use eframe::wgpu;
use nova_core::{Area, Project, left_out_parts, parallel};
use nova_layout::{Bulk, Look};
use nova_vision::{Bounds, Camera, Model, Renderer, Scene};

use crate::app::{Action, NovaApp};
use crate::canvas::BOARD;
use crate::document::Document;
use crate::language::Texts;

/// The most bytes that a file with a model may have.
const LARGEST: u64 = 1 << 26;

/// From where the board is looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Angle {
    Front,
    Back,
    /// From before and above it.
    Tilted,
}

/// What draws, which the window has too.
pub(crate) struct Graphics {
    state: RenderState,
    /// The picture of the board, as the window knows it.
    picture: Option<TextureId>,
}

/// What the picture was drawn for last.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Drawn {
    camera: Camera,
    size: [u32; 2],
    with_parts: bool,
}

/// The board that is looked at.
#[derive(Debug)]
pub(crate) struct ScenePage {
    scene: Scene,
    bounds: Option<Bounds>,
    camera: Camera,
    fit_pending: bool,
    with_parts: bool,
    /// How large the board is, as it is said to the user.
    about: Option<String>,
    notes: Vec<String>,
    /// What draws it, once it was drawn, or why that is not possible.
    renderer: Option<Result<Renderer, String>>,
    drawn: Option<Drawn>,
}

impl ScenePage {
    fn new(document: &Document, texts: &Texts) -> Self {
        let editor = &document.editor;
        let project = &*editor.project().in_variant(editor.variant());
        let look = Look::new(project, &left_out_parts(project));
        let models = Models::read(document, project, &look);
        let mut notes = look.notes.clone();
        let is_box = |bulk: &&Bulk| models.of(project, bulk).is_none();
        match look.parts.iter().filter(is_box).count() {
            0 => {}
            count => notes.push(texts.scene.boxes.replace("{count}", &count.to_string())),
        }
        notes.extend(models.problems.iter().cloned());
        let about = look.area().map(|Area { from, to }| {
            // As many places as are of use, and none that are zero.
            let shown = |length: i64| ((length as f64 / 1e4).round() / 100.0).to_string();
            (texts.scene.size)
                .replace("{width}", &shown(to.x - from.x))
                .replace("{height}", &shown(to.y - from.y))
                .replace("{thickness}", &shown(look.thickness))
        });
        let numbers = &models.numbers;
        let scene = Scene::new(&look, models.models, |bulk| {
            number_of(numbers, project, bulk)
        });
        ScenePage {
            bounds: scene.bounds(),
            scene,
            camera: Camera::default(),
            fit_pending: true,
            with_parts: true,
            about,
            notes,
            renderer: None,
            drawn: None,
        }
    }

    /// Looks from somewhere else at all of the board.
    fn look_from(&mut self, angle: Angle) {
        self.camera = match angle {
            Angle::Front => Camera::front(),
            Angle::Back => Camera::back(),
            Angle::Tilted => Camera::default(),
        };
        self.fit_pending = true;
    }

    /// Moves the camera as the pointer says.
    fn follow_pointer(&mut self, ui: &egui::Ui, response: &egui::Response) {
        let rect = response.rect;
        let size = [rect.width(), rect.height()];
        let moved = response.drag_delta();
        let is_shifting = ui.input(|input| input.modifiers.shift);
        if response.dragged_by(PointerButton::Primary) && !is_shifting {
            let shorter = rect.size().min_elem().max(1.0);
            self.camera.turn(moved.x / shorter, moved.y / shorter);
        } else if response.dragged() {
            self.camera.shift(moved.x, moved.y, size);
        }
        if let Some(pointer) = response.hover_pos() {
            let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta()));
            let factor = zoom * (scroll.y / 200.0).exp();
            if factor != 1.0 {
                let from_middle = pointer - rect.center();
                self.camera.zoom(factor, from_middle.x, from_middle.y, size);
            }
        }
        if response.double_clicked() {
            self.fit_pending = true;
        }
        if let Some(bounds) = self.bounds
            && std::mem::take(&mut self.fit_pending)
        {
            self.camera.fit(&bounds, size);
        }
    }

    /// Draws the board, if something is another way than in the last picture.
    fn draw(&mut self, graphics: &mut Graphics, size: [u32; 2]) -> Result<TextureId, String> {
        let RenderState { device, queue, .. } = &graphics.state;
        let renderer = self.renderer.get_or_insert_with(|| {
            // What is on the graphics card is not needed here any more.
            let scene = std::mem::take(&mut self.scene);
            Renderer::new(device, &scene).map_err(|error| error.to_string())
        });
        let renderer = renderer.as_mut().map_err(|error| error.clone())?;
        let wanted = Drawn {
            camera: self.camera,
            size,
            with_parts: self.with_parts,
        };
        if let Some(picture) = graphics.picture
            && self.drawn == Some(wanted)
        {
            return Ok(picture);
        }
        let background = [BOARD.r(), BOARD.g(), BOARD.b()].map(|part| f32::from(part) / 255.0);
        let (picture, is_new) = renderer.draw(
            device,
            queue,
            &self.camera,
            size,
            background,
            self.with_parts,
        );
        self.drawn = Some(wanted);
        let mut window = graphics.state.renderer.write();
        let filter = wgpu::FilterMode::Linear;
        let id = match graphics.picture {
            Some(id) => {
                if is_new {
                    window.update_egui_texture_from_wgpu_texture(device, picture, filter, id);
                }
                id
            }
            None => window.register_native_texture(device, picture, filter),
        };
        graphics.picture = Some(id);
        Ok(id)
    }
}

/// The models of the parts on a board.
#[derive(Debug, Default)]
struct Models {
    models: Vec<Model>,
    /// Which of them each footprint has.
    numbers: HashMap<String, usize>,
    /// Why some cannot be shown.
    problems: Vec<String>,
}

impl Models {
    fn read(document: &Document, project: &Project, look: &Look) -> Self {
        // The footprints that have each file, which is read once.
        let mut files: BTreeMap<PathBuf, (String, Vec<String>)> = BTreeMap::new();
        for bulk in &look.parts {
            let Some(name) = footprint_of(project, bulk) else {
                continue;
            };
            let footprint = project.libraries.footprint(name);
            let Some(solid) = footprint.and_then(|footprint| footprint.solid.as_ref()) else {
                continue;
            };
            let folder = document.footprint_folder(name).unwrap_or(Path::new(""));
            let (_, names) = files
                .entry(folder.join(solid))
                .or_insert_with(|| (solid.clone(), Vec::new()));
            if !names.iter().any(|known| known == name) {
                names.push(name.to_string());
            }
        }
        let files: Vec<_> = files.into_iter().collect();
        let read = parallel::map(&files, usize::MAX, |(path, _)| read_model(path));
        let mut models = Models::default();
        for ((_, (solid, names)), read) in files.into_iter().zip(read) {
            match read {
                Ok(model) => {
                    let number = models.models.len();
                    models.models.push(model);
                    let numbers = names.into_iter().map(|name| (name, number));
                    models.numbers.extend(numbers);
                }
                Err(error) => models.problems.push(format!("{solid}: {error}")),
            }
        }
        models
    }

    fn of(&self, project: &Project, bulk: &Bulk) -> Option<usize> {
        number_of(&self.numbers, project, bulk)
    }
}

fn footprint_of<'p>(project: &'p Project, bulk: &Bulk) -> Option<&'p str> {
    project.board.parts.get(&bulk.part)?.footprint.as_deref()
}

fn number_of(numbers: &HashMap<String, usize>, project: &Project, bulk: &Bulk) -> Option<usize> {
    numbers.get(footprint_of(project, bulk)?).copied()
}

fn read_model(path: &Path) -> Result<Model, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    // One that cannot be read anyway need not be there.
    if let Err(error @ nova_vision::ModelError::Unknown(_)) = Model::read(&name, b"") {
        return Err(error.to_string());
    }
    let about = std::fs::metadata(path).map_err(|error| error.to_string())?;
    if !about.is_file() {
        return Err("this is not a file".to_string());
    }
    if about.len() > LARGEST {
        return Err(format!("it is larger than {} MB", LARGEST >> 20));
    }
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    Model::read(&name, &bytes).map_err(|error| error.to_string())
}

impl NovaApp {
    /// Learns what the window draws with, and gives back what is not needed
    /// any more.
    pub(crate) fn know_graphics(&mut self, state: Option<&RenderState>) {
        if self.graphics.is_none() {
            self.graphics = state.map(|state| Graphics {
                state: state.clone(),
                picture: None,
            });
        }
        if self.scene.is_none()
            && let Some(graphics) = &mut self.graphics
            && let Some(picture) = graphics.picture.take()
        {
            graphics.state.renderer.write().free_texture(&picture);
        }
    }

    /// Does what was asked for to the board that is looked at. Returns `false`
    /// if it is not, or if it is about something else.
    pub(crate) fn perform_on_scene(&mut self, action: &Action) -> bool {
        let Some(page) = &mut self.scene else {
            let is_asked = *action == Action::ToggleScene;
            if is_asked && self.document.is_some() {
                self.commit_fields();
                self.cursor = None;
                self.message.clear();
                let document = self.document.as_ref();
                self.scene = document.map(|document| ScenePage::new(document, &self.texts));
            }
            return is_asked;
        };
        match action {
            Action::New
            | Action::Open
            | Action::Import
            | Action::OpenPath(_)
            | Action::Save
            | Action::CloseProject
            | Action::Quit
            | Action::Settings
            | Action::ListKeys
            | Action::OpenPlots
            | Action::OpenPlotFolder => return false,
            Action::ZoomIn | Action::ZoomOut => {
                let factor = if *action == Action::ZoomIn { 1.25 } else { 0.8 };
                page.camera.zoom(factor, 0.0, 0.0, [1.0; 2]);
            }
            Action::ZoomToFit => page.fit_pending = true,
            Action::LookFrom(angle) => page.look_from(*angle),
            Action::ShowParts(is_shown) => page.with_parts = *is_shown,
            Action::ToggleScene | Action::ClosePage => self.scene = None,
            // The rest is about the design, which is out of sight.
            _ => {}
        }
        true
    }

    pub(crate) fn scene_panels(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(page) = &self.scene else {
            return;
        };
        let texts = &self.texts.scene;
        egui::Panel::top("actions").show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (name, action) in [
                    (&self.texts.buttons.close, Action::ClosePage),
                    (&self.texts.actions.fit, Action::ZoomToFit),
                    (&texts.front, Action::LookFrom(Angle::Front)),
                    (&texts.back, Action::LookFrom(Angle::Back)),
                    (&texts.tilted, Action::LookFrom(Angle::Tilted)),
                ] {
                    self.action_button(ui, actions, name, action);
                }
                let mut is_shown = page.with_parts;
                if ui.checkbox(&mut is_shown, &texts.parts).changed() {
                    actions.push(Action::ShowParts(is_shown));
                }
            });
        });
        egui::Panel::bottom("status").show(ui, |ui| ui.weak(&texts.hint));
        egui::Panel::right("inspector")
            .default_size(260.0)
            .resizable(true)
            .show(ui, |ui| {
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    ui.heading(&texts.title);
                    ui.label(page.about.as_ref().unwrap_or(&texts.nothing));
                    for note in &page.notes {
                        ui.colored_label(ui.visuals().warn_fg_color, note);
                    }
                });
            });
        egui::CentralPanel::no_frame().show(ui, |ui| self.scene_canvas(ui));
    }

    fn scene_canvas(&mut self, ui: &mut egui::Ui) {
        let Some(page) = &mut self.scene else {
            return;
        };
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let texts = &self.texts.scene;
        response.widget_info(|| WidgetInfo::labeled(Role::Canvas, true, &texts.title));
        page.follow_pointer(ui, &response);
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, BOARD);
        if page.bounds.is_none() {
            return;
        }
        // Each dot of the picture is one of the screen.
        let dots = ui.pixels_per_point();
        let rect = rect.round_to_pixels(dots);
        let size: Vec2 = rect.size() * dots;
        let size = [size.x, size.y].map(|side| side.round().max(1.0) as u32);
        let drawn = match &mut self.graphics {
            Some(graphics) => page.draw(graphics, size),
            None => Err(texts.no_graphics.clone()),
        };
        match drawn {
            Ok(picture) => {
                let whole = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                painter.image(picture, rect, whole, Color32::WHITE);
            }
            Err(error) => {
                let font = FontId::proportional(14.0);
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    error,
                    font,
                    Color32::GRAY,
                );
            }
        }
    }
}
