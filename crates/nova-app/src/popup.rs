//! A window in front of the rest, which waits until it is answered.

use eframe::egui::{self, Id, Modal, ModalResponse};

/// Shows a popup in the middle of the window. No two in it have the same name.
pub(crate) fn popup<R>(
    ctx: &egui::Context,
    name: &str,
    content: impl FnOnce(&mut egui::Ui) -> R,
) -> ModalResponse<R> {
    // What is known about it is kept for all windows at one place.
    let id = Id::unique((name, ctx.viewport_id()));
    let shown = Modal::new(id).show(ctx, content);
    // Where it is and how high it may be depend on how large it was the last
    // time, so it is only right once that stays the same.
    let area = shown.response.rect;
    let known = ctx.data_mut(|data| data.get_temp_mut_or_default::<Option<_>>(id).replace(area));
    if known != Some(area) {
        ctx.request_repaint();
    }
    shown
}
