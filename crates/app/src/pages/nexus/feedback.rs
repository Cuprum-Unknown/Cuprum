//! Catalogue and document failures keep diagnostics behind an explicit disclosure.

use crate::components::{button, focus_ring, pix, scaled};
use crate::palette::*;
use nsh_core::prelude::*;

pub(super) fn catalogue(
    z: Signal<u8>,
    error: impl Fn() -> String + Copy + 'static,
    cached: impl Fn() -> bool + Copy + 'static,
) -> View {
    view().child(when(
        move || !error().is_empty(),
        move || {
            failure(
                z,
                move || {
                    t!(if cached() {
                        "browser.cached"
                    } else {
                        "browser.refresh_failed"
                    })
                },
                error,
                None,
            )
        },
    ))
}

pub(super) fn failure(
    z: Signal<u8>,
    message: impl Fn() -> String + 'static,
    detail: impl Fn() -> String + Clone + 'static,
    retry: Option<Text>,
) -> View {
    let expanded = signal(false);
    let mut line = view()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap(scaled(&z, 6.0))
        .child(pix(message, 11.0, WARN, &z));
    if let Some(retry) = retry {
        line = line.child(retry);
    }
    let toggle = pix(
        move || {
            if expanded.get() {
                format!("{} ▴", t!("report.hide_details"))
            } else {
                format!("{} ▾", t!("common.details"))
            }
        },
        11.0,
        LINK,
        &z,
    )
    .px(scaled(&z, 4.0))
    .py(scaled(&z, 3.0))
    .cursor(Cursor::Pointer)
    .hover(|s| s.bg(theme_color(ACCENT_SURFACE)))
    .focus_visible(focus_ring(&z))
    .accessibility_state(move || AccessibilityState {
        expanded: Some(expanded.get()),
        ..AccessibilityState::default()
    })
    .on_press(move || expanded.update(|v| *v = !*v));
    view()
        .flex_col()
        .gap(scaled(&z, 4.0))
        .child(line.child(toggle))
        .child(when(
            move || expanded.get(),
            move || pix(detail.clone(), 11.0, TEXT_MUTED, &z),
        ))
}

pub(super) fn empty(
    z: Signal<u8>,
    message: impl Fn() -> String + 'static,
    can_clear: impl Fn() -> bool + 'static,
    clear: impl Fn() + Copy + 'static,
) -> View {
    view()
        .flex_col()
        .gap(scaled(&z, 8.0))
        .py(scaled(&z, 8.0))
        .child(pix(message, 12.0, TEXT_MUTED, &z))
        .child(when(can_clear, move || {
            view()
                .flex_row()
                .child(button(&z, move || t!("browser.clear_filters"), true, clear))
        }))
}
