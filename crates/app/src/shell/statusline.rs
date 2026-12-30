//! Transient shell feedback and compact bottom UNI-HEALTH terminal status strip.

use std::time::Duration;

use nsh_core::element::linked_signal;
use nsh_core::prelude::*;

use crate::app_state::Ui;
use crate::components::{border_w, button, meter, pix, pix_c, scaled};
use crate::palette::*;

pub fn notice_toast(ui: &Ui) -> impl IntoElement {
    let z = ui.zoom;
    let notice = ui.notice;
    let report = ui.report_notice;
    let owner = ui.clone();
    let visible = linked_signal(move || !notice.get().is_empty());
    let revision = stored(0u64);
    effect(move || {
        if !notice.get().is_empty() {
            let current = revision.with(|value| {
                *value = value.wrapping_add(1);
                *value
            });
            set_timeout(Duration::from_secs(5), move || {
                if revision.with(|value| *value) == current {
                    visible.set(false);
                }
            });
        }
    });
    when(
        move || visible.get(),
        move || {
            let owner = owner.clone();
            let target = computed(move || {
                report
                    .get()
                    .filter(|(text, _)| text == &notice.get())
                    .map(|(_, op)| op)
            });
            view()
                .absolute()
                .left(scaled(&z, 12.0))
                .bottom(scaled(&z, 30.0))
                .w(relative(0.56))
                .gap(scaled(&z, 4.0))
                .pointer_events(move || {
                    if target.get().is_some() {
                        PointerEvents::Auto
                    } else {
                        PointerEvents::None
                    }
                })
                .p(scaled(&z, 8.0))
                .bg(theme_color(SURFACE))
                .border(scaled(&z, 1.0))
                .border_color(theme_color(ACCENT))
                .child(pix(move || notice.get(), 11.0, TEXT, &z))
                .child(when(
                    move || target.get().is_some(),
                    move || {
                        let ui = owner.clone();
                        view().flex_row().child(button(
                            &z,
                            move || t!("report.open"),
                            true,
                            move || {
                                if let Some(operation) = target.get() {
                                    ui.focus_report(operation);
                                }
                            },
                        ))
                    },
                ))
        },
    )
}

/// Compact in-flow bottom terminal readout strip (never overlaps scrolling content).
pub fn terminal_status_bar(ui: &Ui, window_width: Signal<f32>) -> impl IntoElement {
    let z = ui.zoom;
    let logical_width = move || window_width.get() / f32::from(z.get());
    let profile_ui = ui.clone();
    let mods = ui.mods;
    let github_signed_in = ui.github.signed_in;
    let github_login = ui.github.login;
    let bepinex = ui.bepinex;
    let downloads = ui.downloads;
    let remote_busy = ui.remote_busy;
    let apply_running = ui.apply_running;

    view()
        .flex_row()
        .items_center()
        .justify_between()
        .h(scaled(&z, 22.0))
        .flex_shrink_0()
        .px(scaled(&z, 10.0))
        .gap(scaled(&z, 10.0))
        .bg(theme_color(SURFACE))
        .border_t(border_w(&z))
        .border_t_color(theme_color(BORDER_DIM))
        .child(
            view()
                .flex_row()
                .items_center()
                .flex_1()
                .min_w(px(0.0))
                .gap(scaled(&z, 12.0))
                .overflow_hidden()
                .child(
                    pix(
                        move || {
                            let active = profile_ui.profiles.rows.with(|rows| {
                                rows.iter()
                                    .find(|row| row.active)
                                    .map(|row| row.name.clone())
                                    .unwrap_or_else(|| "-".to_owned())
                            });
                            format!("PROFILE: {active}")
                        },
                        10.0,
                        TEXT,
                        &z,
                    )
                    .truncate(),
                )
                .child(pix(
                    move || format!("MODS: {}", mods.with(Vec::len)),
                    10.0,
                    TEXT_MUTED,
                    &z,
                ))
                .child(when(
                    move || logical_width() >= 420.0,
                    move || pix("STORE: OK", 10.0, SUCCESS, &z),
                ))
                .child(when(
                    move || logical_width() >= 520.0,
                    move || {
                        pix_c(
                            move || {
                                if github_signed_in.get() {
                                    let login =
                                        github_login.get().unwrap_or_else(|| "OK".to_owned());
                                    format!("GIST: @{login}")
                                } else {
                                    "GIST: OFF".to_owned()
                                }
                            },
                            10.0,
                            theme_color_with(move || {
                                if github_signed_in.get() {
                                    INFO
                                } else {
                                    TEXT_MUTED
                                }
                            }),
                            &z,
                        )
                    },
                ))
                .child(when(
                    move || logical_width() >= 640.0,
                    move || {
                        pix_c(
                            move || match bepinex.get() {
                                Some(status) if status.complete => "BEPINEX: OK".to_owned(),
                                Some(_) => "BEPINEX: PARTIAL".to_owned(),
                                None => "BEPINEX: --".to_owned(),
                            },
                            10.0,
                            theme_color_with(move || match bepinex.get() {
                                Some(status) if status.complete => SUCCESS,
                                Some(_) => WARN,
                                None => TEXT_MUTED,
                            }),
                            &z,
                        )
                    },
                )),
        )
        .child(when(
            move || {
                !downloads.get().is_empty() || remote_busy.get().is_some() || apply_running.get()
            },
            move || {
                view()
                    .w(scaled(&z, 96.0))
                    .flex_shrink_0()
                    .child(dynamic(move || {
                        let fraction = downloads.with(|list| {
                            list.first().map_or(0.5, |track| match track.total {
                                Some(total) if total > 0 => {
                                    (track.written as f32 / total as f32).clamp(0.05, 1.0)
                                }
                                _ => 0.5,
                            })
                        });
                        meter(&z, fraction, ACCENT)
                    }))
            },
        ))
}
