//! Keeping copies of what is not saved, and offering them after the program
//! ended before it was.

use std::time::{Duration, Instant, SystemTime};

use eframe::egui;

use super::{Dialog, NovaApp};
use crate::language::Texts;

/// How often a copy of what is not saved is made, if nothing else is said.
pub(super) const EVERY: Duration = Duration::from_secs(5 * 60);

impl NovaApp {
    /// Sets how long changes stay without a copy, or that none is made.
    pub fn set_autosave(&mut self, every: Option<Duration>) {
        self.autosave = every;
        self.copy_due = None;
    }

    /// Makes a copy of what is not saved, once it is time for that.
    pub(super) fn keep_copy(&mut self, ctx: &egui::Context) {
        let (Some(every), Some(document)) = (self.autosave, &mut self.document) else {
            return;
        };
        if self.quitting || !document.lacks_copy() {
            self.copy_due = None;
            return;
        }
        let now = Instant::now();
        let due = *self.copy_due.get_or_insert(now + every);
        if now < due {
            // Also if nothing else happens until then.
            ctx.request_repaint_after(due - now);
            return;
        }
        self.copy_due = None;
        if let Err(error) = document.keep_copy() {
            self.message = error;
        }
    }

    /// Closes the project. What is not saved of it is given up.
    pub(super) fn close_document(&mut self) {
        self.leave_page();
        self.plots = None;
        self.board = None;
        if let Some(mut document) = self.document.take() {
            document.let_go();
        }
    }

    /// Asks what to do with changes that were not saved the last time.
    pub(crate) fn ask_about_lost(&mut self, ctx: &egui::Context, texts: &Texts) {
        let Some(document) = &mut self.document else {
            return;
        };
        let Some(lost) = document.lost() else {
            return;
        };
        let words = &texts.lost;
        let shown = egui::Modal::new(egui::Id::unique("lost")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading(&words.title);
            ui.add_space(4.0);
            ui.label(words.closed.replace("{name}", document.name()));
            let count = match lost.changes {
                1 => words.one_change.clone(),
                count => words.changes.replace("{count}", &count.to_string()),
            };
            ui.label(match lost.at {
                Some(at) => format!("{count} {}", words.kept.replace("{ago}", &ago(at, texts))),
                None => count,
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let recover = ui.button(&words.recover).clicked();
                let discard = ui.button(&texts.buttons.discard).clicked();
                (recover, discard)
            })
            .inner
        });
        match shown.inner {
            (true, _) => {
                if let Err(error) = document.recover(&words.recover) {
                    self.report(error);
                }
            }
            (_, true) => document.forget_copy(),
            _ => self.dialog = Some(Dialog::Lost),
        }
    }
}

/// How long ago something was, such as `12 minutes ago`.
fn ago(at: SystemTime, texts: &Texts) -> String {
    // A clock can be set back.
    let minutes = at.elapsed().unwrap_or_default().as_secs() / 60;
    let words = &texts.lost;
    let (text, count) = match minutes {
        0 => return words.moment.clone(),
        1..120 => (&words.minutes, minutes),
        120..2880 => (&words.hours, minutes / 60),
        _ => (&words.days, minutes / (24 * 60)),
    };
    text.replace("{count}", &count.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_told_as_people_do() {
        let texts = Texts::default();
        let before = |seconds| ago(SystemTime::now() - Duration::from_secs(seconds), &texts);
        assert_eq!(before(20), "less than a minute ago");
        assert_eq!(before(95 * 60), "95 minutes ago");
        assert_eq!(before(5 * 3600 + 100), "5 hours ago");
        assert_eq!(before(3 * 86_400 + 100), "3 days ago");
        let ahead = SystemTime::now() + Duration::from_secs(500);
        assert_eq!(ago(ahead, &texts), "less than a minute ago");
    }
}
