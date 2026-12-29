//! Welcome screen and the fixed, keyboard-accessible step selector.
use super::{LAST_STEP, Ui, go_to, is_busy, skip};
use crate::components::{button, focus_ring, pix, primary_button, scaled};
use crate::palette::*;
use nsh_base::{button as semantic_button, tooltip};
use nsh_core::prelude::*;

const HERO_ICON: ImageAsset = asset!("branding/cuprum-package.png");

const LABELS: [&str; LAST_STEP] = [
    "wizard.appearance.title",
    "wizard.game.title",
    "wizard.bepinex.title",
    "wizard.profile.title",
    "settings.store_folder",
    "wizard.done.title",
];

pub(super) fn welcome(ui: &Ui) -> View {
    let z = ui.zoom;
    let start = ui.clone();
    let later = ui.clone();
    view()
        .flex_col()
        .items_center()
        .gap(scaled(&z, 10.0))
        .w_full()
        .max_w(scaled(&z, 360.0))
        .child(
            image(HERO_ICON)
                .w(scaled(&z, 64.0))
                .h(scaled(&z, 64.0))
                .object_fit(ResizeMode::Contain),
        )
        .child(pix(move || t!("wizard.welcome.title"), 21.0, TEXT, &z).text_center())
        .child(pix(move || t!("wizard.welcome.body"), 12.0, TEXT_MUTED, &z).text_center())
        .child(
            view()
                .pt(scaled(&z, 8.0))
                .flex_col()
                .items_center()
                .gap(scaled(&z, 6.0))
                .child(primary_button(
                    &z,
                    move || t!("wizard.welcome.start"),
                    true,
                    move || go_to(&start, 1),
                ))
                .child(button(
                    &z,
                    move || t!("wizard.welcome.later"),
                    true,
                    move || skip(&later),
                )),
        )
}

pub(super) fn progress(ui: &Ui) -> View {
    let z = ui.zoom;
    let current = ui.setup.step;
    let mut row = view()
        .flex_row()
        .items_center()
        .w_full()
        .max_w(scaled(&z, 340.0));
    for (i, key) in LABELS.into_iter().enumerate() {
        let step = i + 1;
        if step > 1 {
            row = row.child(
                view()
                    .flex_1()
                    .h(scaled(&z, 1.0))
                    .bg(theme_color_with(move || {
                        if current.get() >= step {
                            ACCENT
                        } else {
                            BORDER
                        }
                    })),
            );
        }
        let target = ui.clone();
        let busy_ui = ui.clone();
        let diameter =
            move || px((if current.get() == step { 12.0 } else { 8.0 }) * f32::from(z.get()));
        row = row.child(dynamic(move || {
            let busy = is_busy(&busy_ui);
            let target = target.clone();
            let mut dot = semantic_button()
                .accessibility_label(move || Some(t!(key).into()))
                .w(scaled(&z, 24.0))
                .h(scaled(&z, 24.0))
                .items_center()
                .justify_center()
                .focus_visible(focus_ring(&z))
                .tooltip(tooltip().child(pix(move || t!(key), 11.0, TEXT, &z)))
                .child(
                    view()
                        .rounded_full()
                        .w(diameter)
                        .h(diameter)
                        .border(scaled(&z, 2.0))
                        .border_color(theme_color_with(move || {
                            if busy {
                                BORDER
                            } else if current.get() >= step {
                                ACCENT
                            } else {
                                TEXT_DIM
                            }
                        }))
                        .bg(theme_color_with(move || {
                            if current.get() == step {
                                if busy { TEXT_DIM } else { ACCENT }
                            } else {
                                BG
                            }
                        })),
                );
            if !busy {
                dot = dot
                    .cursor(Cursor::Pointer)
                    .hover(|s| s.bg(theme_color(SURFACE_RAISED)))
                    .on_press(move || go_to(&target, step));
            }
            dot
        }));
    }
    row
}
