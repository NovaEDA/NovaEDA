//! The popup with the layers and the rules of the board.

use eframe::egui::{self, Key, ScrollArea};
use nova_core::{Board, Command, Layer, Limits, Making, NetClass, Rules, Sizes};
use nova_layout::Step;

use super::fields::layer_name;
use crate::app::{Dialog, NovaApp};
use crate::language::{SetupTexts, Texts};
use crate::panels::{Reader, Rows};

/// What is set up, as far as it was typed.
#[derive(Debug)]
pub(crate) struct Setup {
    layers: u8,
    rules: Rules,
    page: Page,
    /// The values on this page, once they were shown.
    rows: Option<Rows>,
    /// Why it cannot be done.
    error: Option<String>,
}

/// What the values are about that are seen at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Page {
    /// The layers, and what nothing goes below.
    Board,
    /// How the board is made.
    Making,
    /// Nets that no class has.
    Defaults,
    /// The class with this place in the list.
    Class(usize),
}

/// What was clicked.
enum Asked {
    Nothing,
    Page(Page),
    New,
    Remove(usize),
    Cancel,
    So,
}

/// How asking went on.
#[derive(Debug, PartialEq)]
pub(crate) enum SetUp {
    /// The popup stays.
    Open,
    /// It was given up.
    Nothing,
    /// It is to be done.
    So,
}

impl Setup {
    fn new(board: &Board) -> Self {
        Setup {
            layers: board.layers,
            rules: board.rules.clone(),
            page: Page::Board,
            rows: None,
            error: None,
        }
    }

    pub(crate) fn show(&mut self, ctx: &egui::Context, texts: &Texts, board: &Board) -> SetUp {
        let words = &texts.setup;
        let modal = egui::Modal::new(egui::Id::unique("setup"));
        let shown = modal.show(ctx, |ui| {
            ui.set_width(560.0);
            ui.heading(&words.title);
            ui.add_space(4.0);
            let mut asked = Asked::Nothing;
            ui.horizontal_top(|ui| {
                // The same for every page, so that the buttons stay in place.
                ui.set_height(270.0);
                ui.vertical(|ui| {
                    ui.set_width(160.0);
                    self.pages(ui, words, &mut asked);
                });
                ui.separator();
                ui.vertical(|ui| self.values(ui, texts, &mut asked));
            });
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button(&texts.buttons.ok).clicked() {
                    asked = Asked::So;
                }
                if ui.button(&texts.buttons.cancel).clicked() {
                    asked = Asked::Cancel;
                }
            });
            asked
        });
        let asked = match shown.inner {
            _ if ctx.input(|i| i.key_pressed(Key::Escape)) => Asked::Cancel,
            // The nets of a class are typed one below the other.
            Asked::Nothing
                if !matches!(self.page, Page::Class(_))
                    && ctx.input(|i| i.key_pressed(Key::Enter)) =>
            {
                Asked::So
            }
            asked => asked,
        };
        match self.answer(asked, texts, board) {
            Ok(answer) => answer,
            Err(error) => {
                self.error = Some(error);
                SetUp::Open
            }
        }
    }

    fn answer(&mut self, asked: Asked, texts: &Texts, board: &Board) -> Result<SetUp, String> {
        match asked {
            Asked::Nothing => return Ok(SetUp::Open),
            Asked::Cancel => return Ok(SetUp::Nothing),
            Asked::Remove(number) => {
                // Whatever was typed for it goes along.
                self.rules.classes.remove(number);
                self.go_to(match number.checked_sub(1) {
                    Some(before) => Page::Class(before),
                    None => Page::Defaults,
                });
                return Ok(SetUp::Open);
            }
            Asked::Page(_) | Asked::New | Asked::So => self.take(texts, board)?,
        }
        match asked {
            Asked::So => return Ok(SetUp::So),
            Asked::New => {
                self.rules.classes.push(NetClass {
                    sizes: self.rules.defaults,
                    ..NetClass::default()
                });
                self.go_to(Page::Class(self.rules.classes.len() - 1));
            }
            Asked::Page(page) => self.go_to(page),
            _ => {}
        }
        Ok(SetUp::Open)
    }

    fn go_to(&mut self, page: Page) {
        self.page = page;
        self.rows = None;
        self.error = None;
    }

    /// The list of the pages.
    fn pages(&self, ui: &mut egui::Ui, words: &SetupTexts, asked: &mut Asked) {
        let mut line = |ui: &mut egui::Ui, page: Page, name: &str| {
            if ui.selectable_label(page == self.page, name).clicked() {
                *asked = Asked::Page(page);
            }
        };
        line(ui, Page::Board, &words.board);
        line(ui, Page::Making, &words.making);
        line(ui, Page::Defaults, &words.defaults);
        ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
            for (number, class) in self.rules.classes.iter().enumerate() {
                let name = match class.name.is_empty() {
                    true => &words.unnamed,
                    false => &class.name,
                };
                line(ui, Page::Class(number), name);
            }
        });
        if ui.button(&words.add).clicked() {
            *asked = Asked::New;
        }
    }

    /// What is on the present page.
    fn values(&mut self, ui: &mut egui::Ui, texts: &Texts, asked: &mut Asked) {
        let words = &texts.setup;
        let (layers, rules, page) = (self.layers, &self.rules, self.page);
        let rows = self.rows.get_or_insert_with(|| {
            let mut rows = Rows::default();
            match page {
                Page::Board => {
                    rows.text(&words.layers, layers.to_string());
                    for (title, limit) in limit_rows(&mut rules.limits.clone(), words) {
                        rows.length(title, *limit);
                    }
                }
                Page::Making => {
                    let making = &rules.making;
                    rows.length(&words.thickness, making.thickness);
                    rows.length(&words.paste, making.paste);
                    rows.flag(&words.open_vias, making.open_vias);
                }
                Page::Defaults => put_sizes(&mut rows, &rules.defaults, words),
                Page::Class(number) => {
                    let class = &rules.classes[number];
                    rows.text(&words.name, &*class.name);
                    rows.lines(&words.nets, class.nets.join("\n"), &words.nets_hint);
                    put_sizes(&mut rows, &class.sizes, words);
                }
            }
            rows
        });
        if rows.show(ui, page).typed {
            self.error = None;
        }
        if page == Page::Board {
            ui.add_space(4.0);
            ui.weak(&words.limits);
        }
        if let Page::Class(number) = page
            && ui.button(&words.remove).clicked()
        {
            *asked = Asked::Remove(number);
        }
    }

    /// Takes over what was typed on the present page.
    fn take(&mut self, texts: &Texts, board: &Board) -> Result<(), String> {
        let Some(rows) = &self.rows else {
            return Ok(());
        };
        let mut form = rows.read(texts);
        match self.page {
            Page::Board => {
                self.layers = read_layers(&mut form, texts, board)?;
                let mut limits = self.rules.limits;
                for (_, limit) in limit_rows(&mut limits, &texts.setup) {
                    *limit = form.gap()?;
                }
                self.rules.limits = limits;
            }
            Page::Making => {
                self.rules.making = Making {
                    thickness: form.size()?,
                    paste: form.gap()?,
                    open_vias: form.flag(),
                };
            }
            Page::Defaults => self.rules.defaults = read_sizes(&mut form, texts)?,
            Page::Class(number) => {
                let name = (form.given()).ok_or_else(|| texts.setup.no_name.clone())?;
                let mut others = (self.rules.classes.iter()).enumerate();
                if others.any(|(other, class)| other != number && class.name == name) {
                    return Err(texts.setup.taken.replace("{name}", &name));
                }
                self.rules.classes[number] = NetClass {
                    name,
                    nets: form.lines(),
                    sizes: read_sizes(&mut form, texts)?,
                };
            }
        }
        Ok(())
    }

    fn commands(self) -> Vec<Command> {
        vec![
            Command::SetLayers(self.layers),
            Command::SetRules(self.rules),
        ]
    }
}

/// The limits with their titles, in the order they are listed.
fn limit_rows<'l>(limits: &'l mut Limits, words: &'l SetupTexts) -> [(&'l str, &'l mut i64); 9] {
    [
        (&words.clearance, &mut limits.clearance),
        (&words.width, &mut limits.width),
        (&words.via, &mut limits.via),
        (&words.drill, &mut limits.drill),
        (&words.ring, &mut limits.ring),
        (&words.hole_gap, &mut limits.hole_gap),
        (&words.hole_clearance, &mut limits.hole_clearance),
        (&words.edge_clearance, &mut limits.edge_clearance),
        (&words.mask, &mut limits.mask),
    ]
}

fn put_sizes(rows: &mut Rows, sizes: &Sizes, words: &SetupTexts) {
    rows.length(&words.clearance, sizes.clearance);
    rows.length(&words.width, sizes.width);
    rows.length(&words.via, sizes.via);
    rows.length(&words.drill, sizes.drill);
}

fn read_sizes(form: &mut Reader, texts: &Texts) -> Result<Sizes, String> {
    let sizes = Sizes {
        clearance: form.gap()?,
        width: form.size()?,
        via: form.size()?,
        drill: form.size()?,
    };
    match sizes.drill < sizes.via {
        true => Ok(sizes),
        false => Err(texts.board.wide_hole.clone()),
    }
}

/// How many layers there are to be, which are enough for what is there.
fn read_layers(form: &mut Reader, texts: &Texts, board: &Board) -> Result<u8, String> {
    let text = form.text();
    let known = Board::LEAST_LAYERS..=Board::MOST_LAYERS;
    let Some(layers) = text.parse().ok().filter(|layers| known.contains(layers)) else {
        let message = texts.setup.no_layers.replace("{text}", text);
        return Err(message
            .replace("{least}", &known.start().to_string())
            .replace("{most}", &known.end().to_string()));
    };
    let used = board.layers_in_use();
    if layers < used {
        let name = layer_name(Layer::Inner(used - Board::LEAST_LAYERS), &texts.board);
        return Err(texts.setup.used.replace("{name}", &name));
    }
    Ok(layers)
}

impl NovaApp {
    /// Shows the layers and rules of the board to change them.
    pub(super) fn ask_to_set_up(&mut self) {
        self.commit_fields();
        if let Some(editor) = self.editor() {
            let setup = Setup::new(&editor.project().board);
            self.dialog = Some(Dialog::Setup(Box::new(setup)));
        }
    }

    pub(crate) fn set_up(&mut self, setup: Setup) {
        let step = Step {
            name: "Set up the board".into(),
            commands: setup.commands(),
        };
        self.change_board(|_, _| Some(step));
    }
}
