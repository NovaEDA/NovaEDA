//! The popup that makes a footprint from the numbers of a data sheet.

use eframe::egui::{self, Key, Popup, Sense, Vec2};
use nova_core::{Footprint, Size};
use nova_layout::packages::{Package, Pattern};
use nova_layout::{Place, area_of, footprint_marks};

use super::UNIT;
use crate::app::{Dialog, NovaApp};
use crate::canvas::{BOARD, Colors, View, paint_marks};
use crate::language::{MakeTexts, Texts};
use crate::panels::{Reader, Rows};

/// How large the picture is.
const PICTURE: Vec2 = Vec2::new(340.0, 400.0);

/// The numbers as far as they were typed, and what comes of them.
#[derive(Debug)]
pub(crate) struct Making {
    package: Package,
    rows: Rows,
    /// What the footprint was made of last, so that it is only made again if
    /// something was typed.
    pattern: Option<Pattern>,
    made: Result<Footprint, String>,
    /// Why it cannot be saved.
    pub error: Option<String>,
}

/// How asking went on.
#[derive(Debug, PartialEq)]
pub(crate) enum Made {
    /// The popup stays.
    Open,
    /// It was given up.
    Nothing,
    /// It is to be saved as it is.
    So,
}

impl Making {
    pub(crate) fn new(texts: &Texts) -> Self {
        let pattern = Pattern::example(Package::default());
        Making {
            package: pattern.package,
            rows: rows_of("", &pattern, texts),
            pattern: None,
            made: Err(String::new()),
            error: None,
        }
    }

    pub(crate) fn show(&mut self, ctx: &egui::Context, texts: &Texts, colors: &Colors) -> Made {
        // Escape closes an open list first.
        let is_picking = Popup::is_any_open(ctx);
        let modal = egui::Modal::new(egui::Id::unique("make footprint"));
        let shown = modal.show(ctx, |ui| {
            ui.heading(&texts.make.title);
            ui.add_space(4.0);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(300.0);
                    if self.rows.show(ui, "make footprint").typed {
                        self.error = None;
                    }
                });
                self.update(texts);
                self.picture(ui, colors);
            });
            // Always there, so that nothing moves while it is typed.
            let wrong = self.error.as_ref().or(self.made.as_ref().err());
            let wrong = wrong.map_or(" ", String::as_str);
            ui.colored_label(ui.visuals().error_fg_color, wrong);
            ui.separator();
            ui.horizontal(|ui| {
                let so = ui.button(&texts.buttons.create).clicked();
                (so, ui.button(&texts.buttons.cancel).clicked())
            })
            .inner
        });
        let (so, cancel) = shown.inner;
        let pressed = |key| !is_picking && ctx.input(|i| i.key_pressed(key));
        if cancel || pressed(Key::Escape) {
            Made::Nothing
        } else if so || pressed(Key::Enter) {
            Made::So
        } else {
            Made::Open
        }
    }

    /// Makes the footprint again if something else was typed.
    fn update(&mut self, texts: &Texts) {
        let mut form = self.rows.read(texts);
        let name = form.text().to_string();
        let package = form.choice(&Package::ALL);
        if package != self.package {
            self.package = package;
            self.rows = rows_of(&name, &Pattern::example(package), texts);
            form = self.rows.read(texts);
            form.text();
            form.choice(&Package::ALL);
        }
        match read(&mut form, package, texts) {
            Ok(pattern) if self.pattern.as_ref() == Some(&pattern) => {}
            Ok(pattern) => {
                self.made = pattern.make("").map_err(|error| error.to_string());
                self.pattern = Some(pattern);
            }
            Err(error) => {
                self.made = Err(error);
                self.pattern = None;
            }
        }
    }

    fn picture(&self, ui: &mut egui::Ui, colors: &Colors) {
        let (rect, _) = ui.allocate_exact_size(PICTURE, Sense::hover());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 4.0, BOARD);
        if let Ok(footprint) = &self.made {
            let marks = footprint_marks(footprint, &Place::LIBRARY);
            let bounds = area_of(&marks).map(|area| (area.from, area.to));
            let view = View::fitting(rect, bounds, UNIT);
            paint_marks(&painter, &view, &marks, colors);
        }
    }

    /// The footprint under the name that was typed.
    fn footprint(&self, texts: &Texts) -> Result<Footprint, String> {
        Ok(Footprint {
            name: self.rows.read(texts).text().to_string(),
            ..self.made.clone()?
        })
    }
}

impl NovaApp {
    /// Asks for the numbers of a new footprint.
    pub(crate) fn ask_to_make_footprint(&mut self) {
        let making = Making::new(&self.texts);
        self.dialog = Some(Dialog::Make(Box::new(making)));
    }

    /// Saves what was made in the project, and opens it.
    pub(crate) fn make_footprint(&mut self, making: &Making) -> Result<(), String> {
        let footprint = making.footprint(&self.texts)?;
        self.check_new_footprint(&footprint.name)?;
        if let Some(document) = &mut self.document {
            document.save_footprint(footprint.clone(), None)?;
        }
        self.show_footprint(footprint);
        Ok(())
    }
}

fn package_name(package: Package, words: &MakeTexts) -> &str {
    match package {
        Package::Chip => &words.chip,
        Package::TwoSides => &words.two_sides,
        Package::Tab => &words.with_tab,
        Package::FourSides => &words.four_sides,
        Package::Header => &words.header,
        Package::Balls => &words.balls,
    }
}

/// The name, the package and the numbers that it has a use for.
fn rows_of(name: &str, pattern: &Pattern, texts: &Texts) -> Rows {
    let words = &texts.make;
    let package = pattern.package;
    let mut rows = Rows::default();
    rows.text(&texts.symbol.name, name);
    rows.choice(&words.package, &package, &Package::ALL, |package| {
        package_name(*package, words)
    });
    let sized = |rows: &mut Rows, titles: [&str; 2], size: Size| {
        rows.length(titles[0], size.width);
        rows.length(titles[1], size.height);
    };
    let has = Uses::of(package);
    if has.rows {
        let title = match package {
            Package::FourSides => &words.beside,
            Package::Header | Package::Balls => &words.rows,
            _ => &words.on_each_side,
        };
        rows.text(title, pattern.rows.to_string());
    }
    if has.columns {
        let title = match package {
            Package::FourSides => &words.above,
            _ => &words.columns,
        };
        rows.text(title, pattern.columns.to_string());
    }
    if has.rows {
        rows.length(&words.pitch, pattern.pitch);
    }
    if has.across {
        rows.length(&words.across, pattern.span.width);
    }
    if has.down {
        rows.length(&words.down, pattern.span.height);
    }
    sized(
        &mut rows,
        [&words.pad_width, &words.pad_height],
        pattern.pad,
    );
    if has.drill {
        rows.length(&words.drill, pattern.drill);
    }
    let titles = [&*words.body_width, &*words.body_height];
    sized(&mut rows, titles, pattern.body);
    if has.slug {
        let titles = match package {
            Package::Tab => [&*words.tab_width, &*words.tab_height],
            _ => [&*words.middle_width, &*words.middle_height],
        };
        sized(&mut rows, titles, pattern.slug.unwrap_or_default());
    }
    if has.rows {
        let without: Vec<_> = pattern.without.iter().map(usize::to_string).collect();
        rows.hinted(&words.without, without.join(", "), "2, 5");
    } else {
        rows.flag(&words.polar, pattern.is_polar);
    }
    rows
}

/// Reads what [`rows_of`] put there after the package.
fn read(form: &mut Reader, package: Package, texts: &Texts) -> Result<Pattern, String> {
    let has = Uses::of(package);
    let count = |form: &mut Reader| {
        let text = form.text();
        let found = text.parse::<usize>();
        found.map_err(|_| texts.repeat.no_count.replace("{text}", text))
    };
    let sized = |form: &mut Reader| -> Result<Size, String> {
        Ok(Size {
            width: form.gap()?,
            height: form.gap()?,
        })
    };
    let mut pattern = Pattern {
        package,
        ..Pattern::default()
    };
    if has.rows {
        pattern.rows = count(form)?;
    }
    if has.columns {
        pattern.columns = count(form)?;
    }
    if has.rows {
        pattern.pitch = form.gap()?;
    }
    if has.across {
        pattern.span.width = form.gap()?;
    }
    if has.down {
        pattern.span.height = form.gap()?;
    }
    pattern.pad = sized(form)?;
    if has.drill {
        pattern.drill = form.gap()?;
    }
    pattern.body = sized(form)?;
    if has.slug {
        let slug = sized(form)?;
        pattern.slug = (slug != Size::default()).then_some(slug);
    }
    if has.rows {
        let text = form.text();
        let places = text.split([',', ' ']).filter(|place| !place.is_empty());
        let places: Result<_, _> = places.map(str::parse).collect();
        let wrong = |_| texts.make.no_places.replace("{text}", text);
        pattern.without = places.map_err(wrong)?;
    } else {
        pattern.is_polar = form.flag();
    }
    Ok(pattern)
}

/// The numbers that a package has a use for.
struct Uses {
    /// Several rows, with their pitch.
    rows: bool,
    columns: bool,
    /// The way between the left and the right side.
    across: bool,
    /// The way between the upper and the lower side.
    down: bool,
    drill: bool,
    slug: bool,
}

impl Uses {
    fn of(package: Package) -> Self {
        use Package::{Balls, Chip, FourSides, Header, Tab, TwoSides};
        Uses {
            rows: package != Chip,
            columns: matches!(package, FourSides | Header | Balls),
            across: !matches!(package, Header | Balls),
            down: package == FourSides,
            drill: matches!(package, Chip | TwoSides | Header),
            slug: matches!(package, TwoSides | Tab | FourSides),
        }
    }
}
