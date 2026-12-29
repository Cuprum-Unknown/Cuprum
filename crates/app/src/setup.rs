//! First-run setup wizard, mounted over the shell.

mod navigation;
mod profile;
use self::profile::ProfileStep;

use std::path::Path;

use crate::app_state::Ui;
use crate::components::{
    button, panel, pix, pix_c, primary_button, scaled, spinner, text_input, wrap_row,
};
use crate::i18n;
use crate::palette::{
    ACCENT, BG, BORDER, BORDER_DIM, DANGER, SURFACE_RAISED, TEXT, TEXT_DIM, TEXT_MUTED, WARN,
    theme_color, theme_color_with,
};
use cuprum_core::install::Mode;
use cuprum_core::settings::Settings;
use nsh_core::keymap::When;
use nsh_core::prelude::*;

const APPEARANCE_STEP: usize = 1;
const GAME_STEP: usize = 2;
pub(super) const BEPINEX_STEP: usize = 3;
const PROFILE_STEP: usize = 4;
const STORE_STEP: usize = 5;
const LAST_STEP: usize = 6;

#[derive(Clone)]
pub struct Setup {
    pub open: Signal<bool>,
    pub step: Signal<usize>,
    pub game_draft: Signal<String>,
    pub store_draft: Signal<String>,
    pub store_error: Signal<String>,
    pub error: Signal<String>,
    auto_detected: Signal<bool>,
    profile: Signal<ProfileStep>,
    inspection: Signal<u64>,
}

impl Setup {
    pub fn new(settings: &Settings, open: bool) -> Self {
        Self {
            open: signal(open),
            step: signal(0usize),
            game_draft: signal(settings.game_path.clone()),
            store_draft: signal(settings.store_path.clone()),
            store_error: signal(String::new()),
            error: signal(String::new()),
            auto_detected: signal(false),
            profile: signal(ProfileStep::Idle),
            inspection: signal(0),
        }
    }
}

pub fn open(ui: &Ui) {
    let settings = ui.settings.get();
    ui.setup.game_draft.set(settings.game_path);
    ui.setup.store_draft.set(settings.store_path);
    ui.setup.store_error.set(String::new());
    ui.setup.error.set(String::new());
    ui.setup.auto_detected.set(false);
    ui.setup.profile.set(ProfileStep::Idle);
    ui.setup.inspection.update(|id| *id = id.wrapping_add(1));
    ui.setup.step.set(0);
    ui.setup.open.set(true);
}

pub(crate) fn open_profiles(ui: &Ui) {
    open(ui);
    ui.setup.step.set(PROFILE_STEP);
    profile::inspect(ui);
}

pub(super) fn is_busy(ui: &Ui) -> bool {
    ui.setup.profile.with(ProfileStep::busy) || ui.bepinex_busy.get()
}

pub fn wizard(ui: &Ui) -> View {
    let dismiss = ui.clone();
    on_key_with(
        "escape",
        KeyOptions {
            when: When::NotEditing,
            ..Default::default()
        },
        move |_| skip(&dismiss),
    );
    let z = ui.zoom;
    let step = ui.setup.step;
    let error = ui.setup.error;
    let body = ui.clone();
    let controls = ui.clone();
    let height = signal(0.0_f32);
    view()
        .flex_1()
        .min_h(px(0.0))
        .flex_col()
        .bg(theme_color(BG))
        .child(
            view()
                .flex_col()
                .flex_1()
                .min_h(px(0.0))
                .on_layout(move |bounds: &Bounds<Points>| {
                    if height.get_untracked() != bounds.size.height.0 {
                        height.set(bounds.size.height.0);
                    }
                })
                .child(dynamic(move || {
                    let index = step.get();
                    let mut content = view()
                        .flex_col()
                        .w_full()
                        .min_h(move || px(height.get()))
                        .p(scaled(&z, 16.0))
                        .items_center()
                        .justify_center()
                        .gap(scaled(&z, 8.0))
                        .bind_motion(&step_fade());
                    content = if index == 0 {
                        content.child(navigation::welcome(&body))
                    } else {
                        content.child(
                            panel(&z, move || t!("wizard.title"), step_content(&body))
                                .w_full()
                                .max_w(scaled(&z, 480.0))
                                .flex_shrink_0(),
                        )
                    };
                    scroll().flex_1().scrollbar(true).child(content.child(when(
                        move || !error.get().is_empty(),
                        move || pix(move || error.get(), 11.0, DANGER, &z),
                    )))
                })),
        )
        .child(when(
            move || step.get() != 0,
            move || {
                view()
                    .flex_col()
                    .flex_shrink_0()
                    .items_center()
                    .px(scaled(&z, 14.0))
                    .pb(scaled(&z, 12.0))
                    .child(pix(
                        move || t!("wizard.step_label", step = step.get(), total = LAST_STEP),
                        11.0,
                        TEXT_MUTED,
                        &z,
                    ))
                    .child(navigation::progress(&controls))
                    .child(footer(&controls).max_w(scaled(&z, 480.0)))
            },
        ))
}

fn step_fade() -> Motion {
    motion().entering(
        MotionPreset::FadeIn
            .spec()
            .timing(|_| KeyframeTiming::new(200.0)),
    )
}

fn step_content(ui: &Ui) -> View {
    match ui.setup.step.get() {
        APPEARANCE_STEP => appearance(ui),
        GAME_STEP => game(ui),
        BEPINEX_STEP => bepinex(ui),
        PROFILE_STEP => profile::content(ui),
        STORE_STEP => storage(ui),
        _ => done(ui),
    }
}

fn appearance(ui: &Ui) -> View {
    let z = ui.zoom;
    let mut scales = wrap_row(&z, 8.0);
    for level in 1..=3 {
        scales = scales.child(crate::pages::zoom_button(ui, level));
    }
    let mut languages = wrap_row(&z, 8.0);
    for index in 0..i18n::LANGUAGES.len() {
        languages = languages.child(crate::pages::language_button(ui, index, &z));
    }
    view()
        .flex_col()
        .gap(scaled(&z, 10.0))
        .child(pix(move || t!("wizard.appearance.title"), 14.0, ACCENT, &z))
        .child(pix(move || t!("settings.language"), 12.0, TEXT_MUTED, &z))
        .child(languages)
        .child(pix(
            move || t!("settings.interface_scale"),
            12.0,
            TEXT_MUTED,
            &z,
        ))
        .child(scales)
}

fn game(ui: &Ui) -> View {
    let z = ui.zoom;
    let draft = ui.setup.game_draft;
    let settings = ui.settings;
    let browse_ui = ui.clone();
    let detect_ui = ui.clone();
    let placeholder = move || {
        if cfg!(windows) {
            r"C:\Program Files (x86)\Steam\steamapps\common\Casualties Unknown".to_owned()
        } else {
            t!("wizard.game.placeholder")
        }
    };
    view()
        .flex_col()
        .gap(scaled(&z, 8.0))
        .child(pix(move || t!("wizard.game.title"), 14.0, ACCENT, &z))
        .child(pix(move || t!("wizard.game.hint"), 11.0, TEXT_MUTED, &z))
        .child(folder_input(&z, draft, placeholder))
        .child(
            wrap_row(&z, 8.0)
                .child(primary_button(
                    &z,
                    move || t!("wizard.game.detect"),
                    true,
                    move || detect(&detect_ui),
                ))
                .child(button(
                    &z,
                    move || t!("wizard.game.browse"),
                    true,
                    move || browse(&browse_ui),
                )),
        )
        .child(pix(
            move || {
                let path = settings.get().game_path;
                if path.trim().is_empty() {
                    t!("wizard.game.not_set")
                } else {
                    t!("wizard.game.detected", path = path)
                }
            },
            11.0,
            TEXT_DIM,
            &z,
        ))
        .child(when(
            move || {
                let path = settings.get().game_path;
                let trimmed = path.trim();
                !trimmed.is_empty() && !cuprum_core::paths::has_game_executable(Path::new(trimmed))
            },
            move || pix(move || t!("wizard.game.exe_missing"), 11.0, WARN, &z),
        ))
}

fn bepinex(ui: &Ui) -> View {
    let z = ui.zoom;
    let label_ui = ui.clone();
    let tone_ui = ui.clone();
    let version_ui = ui.clone();
    let actions_ui = ui.clone();
    let busy = ui.bepinex_busy;
    let status_text = ui.bepinex_status_text;
    view()
        .flex_col()
        .gap(scaled(&z, 8.0))
        .child(pix(move || t!("wizard.bepinex.title"), 14.0, ACCENT, &z))
        .child(pix(
            move || t!("wizard.bepinex.intro"),
            11.0,
            TEXT_MUTED,
            &z,
        ))
        .child(pix_c(
            move || {
                let Some(status) = label_ui.bepinex.get() else {
                    return t!("wizard.bepinex.unavailable");
                };
                if status.il2cpp {
                    return t!("wizard.bepinex.il2cpp");
                }
                if status.complete {
                    return t!("wizard.bepinex.installed");
                }
                if status.installed {
                    return t!("wizard.bepinex.incomplete");
                }
                t!("wizard.bepinex.not_installed")
            },
            12.0,
            theme_color_with(move || {
                let Some(status) = tone_ui.bepinex.get() else {
                    return TEXT_DIM;
                };
                if status.il2cpp {
                    DANGER
                } else if status.complete {
                    ACCENT
                } else if status.installed {
                    WARN
                } else {
                    TEXT_MUTED
                }
            }),
            &z,
        ))
        .child(when(
            move || {
                version_ui
                    .bepinex
                    .get()
                    .is_some_and(|s| s.version.is_some() || s.major.is_some())
            },
            {
                let version_ui = ui.clone();
                move || {
                    let version_ui = version_ui.clone();
                    pix(
                        move || {
                            let Some(status) = version_ui.bepinex.get() else {
                                return String::new();
                            };
                            match (&status.version, status.major) {
                                (Some(version), _) => {
                                    t!("wizard.bepinex.version", version = version)
                                }
                                (None, Some(major)) => t!("wizard.bepinex.major", major = major),
                                _ => String::new(),
                            }
                        },
                        11.0,
                        TEXT_DIM,
                        &z,
                    )
                }
            },
        ))
        .child(dynamic(move || bepinex_controls(&actions_ui)))
        .child(
            wrap_row(&z, 6.0)
                .child(when(move || busy.get(), move || spinner(&z)))
                .child(when(
                    move || !status_text.get().is_empty(),
                    move || pix(move || status_text.get(), 10.0, WARN, &z).max_w(percentage(1.0)),
                )),
        )
        .child(pix(move || t!("wizard.bepinex.note"), 11.0, TEXT_DIM, &z))
}

fn bepinex_controls(ui: &Ui) -> View {
    let z = ui.zoom;
    if let Some(pending) = ui.bepinex_pending.get() {
        let release = pending.release.label();
        let count = pending.plan.files.len();
        let conflicts = pending.plan.conflicts.len();
        let apply_ui = ui.clone();
        let cancel_ui = ui.clone();
        let busy = ui.bepinex_busy.get();
        return view()
            .flex_col()
            .gap(scaled(&z, 6.0))
            .p(scaled(&z, 8.0))
            .bg(theme_color(SURFACE_RAISED))
            .border(scaled(&z, 1.0))
            .border_color(theme_color(BORDER_DIM))
            .child(pix(
                move || {
                    t!(
                        "wizard.bepinex.ready",
                        release = release.clone(),
                        count = count
                    )
                },
                11.0,
                TEXT,
                &z,
            ))
            .child(when(
                move || conflicts > 0,
                move || {
                    pix(
                        move || t!("wizard.bepinex.conflicts", count = conflicts),
                        11.0,
                        DANGER,
                        &z,
                    )
                },
            ))
            .child(
                wrap_row(&z, 8.0)
                    .child(primary_button(
                        &z,
                        move || t!("wizard.bepinex.confirm_install"),
                        !busy && conflicts == 0,
                        move || apply_ui.apply_bepinex(),
                    ))
                    .child(button(
                        &z,
                        move || t!("common.cancel"),
                        !busy,
                        move || cancel_ui.cancel_bepinex(),
                    )),
            );
    }

    let Some(status) = ui.bepinex.get() else {
        return view();
    };
    if status.il2cpp || status.complete {
        return view();
    }
    let busy = ui.bepinex_busy.get();
    let install_ui = ui.clone();
    let refresh_ui = ui.clone();
    let installed = status.installed;
    wrap_row(&z, 8.0)
        .child(primary_button(
            &z,
            move || {
                if installed {
                    t!("bepinex.repair")
                } else {
                    t!("bepinex.install")
                }
            },
            !busy,
            move || {
                if installed {
                    install_ui.bepinex_confirm.set(true);
                } else {
                    install_ui.prepare_bepinex(Mode::Fresh);
                }
            },
        ))
        .child(button(
            &z,
            move || t!("common.refresh"),
            !busy,
            move || refresh_ui.refresh_bepinex(),
        ))
}

fn storage(ui: &Ui) -> View {
    let z = ui.zoom;
    let store = ui.setup.store_draft;
    let store_error = ui.setup.store_error;
    let current_ui = ui.clone();
    let store_default = {
        let ui = ui.clone();
        move || ui.store_folder_path()
    };
    let browse_ui = ui.clone();
    let reset_ui = ui.clone();
    view()
        .flex_col()
        .gap(scaled(&z, 8.0))
        .child(pix(move || t!("settings.store_folder"), 14.0, ACCENT, &z))
        .child(pix(move || t!("wizard.store.intro"), 11.0, TEXT_MUTED, &z))
        .child(pix(
            move || {
                t!(
                    "wizard.game.detected",
                    path = current_ui.store_folder_path()
                )
            },
            11.0,
            TEXT_DIM,
            &z,
        ))
        .child(folder_input(&z, store, store_default))
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(scaled(&z, 8.0))
                .child(button(
                    &z,
                    move || t!("settings.store_browse"),
                    true,
                    move || browse_store(&browse_ui),
                ))
                .child(button(
                    &z,
                    move || t!("settings.store_reset"),
                    true,
                    move || reset_store(&reset_ui),
                )),
        )
        .child(pix(move || t!("settings.store_hint"), 11.0, TEXT_DIM, &z))
        .child(when(
            move || !store_error.get().is_empty(),
            move || pix(move || store_error.get(), 11.0, DANGER, &z),
        ))
}

fn done(ui: &Ui) -> View {
    let z = ui.zoom;
    let settings = ui.settings;
    let game = move || {
        let path = settings.get().game_path;
        if path.trim().is_empty() {
            t!("wizard.game.not_set")
        } else {
            path
        }
    };
    let store = {
        let ui = ui.clone();
        move || ui.store_folder_path()
    };
    let scale = move || format!("{}×", settings.get().ui_scale);
    let language = move || i18n::language_label(&settings.get().language);
    let profile = ui.setup.profile;
    view()
        .flex_col()
        .gap(scaled(&z, 6.0))
        .child(pix(move || t!("wizard.done.title"), 14.0, ACCENT, &z))
        .child(pix(move || t!("wizard.done.body"), 12.0, TEXT, &z))
        .child(summary_row(&z, move || t!("wizard.done.game"), game))
        .child(summary_row(
            &z,
            move || t!("wizard.profile.title"),
            move || match profile.get() {
                ProfileStep::Active(name) => name,
                ProfileStep::Inspecting => t!("wizard.profile.inspecting"),
                _ => t!("wizard.profile.later"),
            },
        ))
        .child(summary_row(&z, move || t!("settings.store_folder"), store))
        .child(summary_row(
            &z,
            move || t!("settings.interface_scale"),
            scale,
        ))
        .child(summary_row(
            &z,
            move || t!("wizard.done.language"),
            language,
        ))
}

fn summary_row(
    z: &Signal<u8>,
    label: impl IntoReactive<SharedString>,
    value: impl IntoReactive<SharedString>,
) -> View {
    let z = *z;
    wrap_row(&z, 8.0)
        .justify_between()
        .min_h(scaled(&z, 24.0))
        .px(scaled(&z, 6.0))
        .py(scaled(&z, 4.0))
        .border_b(scaled(&z, 1.0))
        .border_b_color(theme_color(BORDER))
        .child(pix(label, 11.0, TEXT_MUTED, &z).max_w(percentage(1.0)))
        .child(pix(value, 11.0, TEXT, &z).max_w(percentage(1.0)))
}

fn folder_input(
    z: &Signal<u8>,
    value: Signal<String>,
    placeholder: impl IntoReactive<String>,
) -> impl IntoElement {
    let z = *z;
    text_input(&z)
        .value(value)
        .placeholder(placeholder)
        .h(scaled(&z, 26.0))
        .w_full()
        .on_change(move |text: &str| value.set(text.to_owned()))
}

fn footer(ui: &Ui) -> View {
    let z = ui.zoom;
    let step = ui.setup.step;
    let profile = ui.setup.profile;
    let back_ui = ui.clone();
    let skip_ui = ui.clone();
    let finish_ui = ui.clone();
    let next_ui = ui.clone();
    let busy_back = ui.clone();
    let busy_skip = ui.clone();
    let busy_next = ui.clone();
    view()
        .flex_row()
        .items_center()
        .justify_between()
        .flex_wrap()
        .gap(scaled(&z, 4.0))
        .w_full()
        .child(when(
            move || step.get() > 0 && !is_busy(&busy_back),
            move || {
                let ui = back_ui.clone();
                button(
                    &z,
                    move || t!("wizard.back"),
                    true,
                    move || go_to(&ui, step.get().saturating_sub(1)),
                )
            },
        ))
        .child(
            wrap_row(&z, 8.0)
                .child(when(
                    move || step.get() < LAST_STEP && !is_busy(&busy_skip),
                    move || {
                        let ui = skip_ui.clone();
                        button(&z, move || t!("wizard.skip"), true, move || skip(&ui))
                    },
                ))
                .child(
                    when(
                        move || step.get() == LAST_STEP,
                        move || {
                            let ui = finish_ui.clone();
                            primary_button(
                                &z,
                                move || t!("wizard.finish"),
                                true,
                                move || finish(&ui),
                            )
                        },
                    )
                    .otherwise(move || {
                        let ui = next_ui.clone();
                        let busy_ui = busy_next.clone();
                        dynamic(move || {
                            let ui = ui.clone();
                            button(
                                &z,
                                move || {
                                    if step.get() == PROFILE_STEP
                                        && !profile
                                            .with(|state| matches!(state, ProfileStep::Active(_)))
                                    {
                                        t!("wizard.profile.defer")
                                    } else {
                                        t!("wizard.next")
                                    }
                                },
                                !is_busy(&busy_ui),
                                move || go_to(&ui, step.get() + 1),
                            )
                        })
                    }),
                ),
        )
}

pub(super) fn go_to(ui: &Ui, target: usize) {
    let step = ui.setup.step.get_untracked();
    if target == step || target > LAST_STEP || is_busy(ui) {
        return;
    }
    ui.setup.error.set(String::new());
    ui.setup.store_error.set(String::new());
    if target > step {
        let saved = match step {
            GAME_STEP => ui.save_setup_game(&ui.setup.game_draft.get()),
            STORE_STEP => {
                if let Err(error) = ui.save_store(&ui.setup.store_draft.get()) {
                    ui.setup.store_error.set(error);
                    return;
                }
                Ok(())
            }
            _ => Ok(()),
        };
        if let Err(error) = saved {
            ui.setup.error.set(error);
            return;
        }
        if step == GAME_STEP {
            ui.setup.game_draft.set(ui.settings.get().game_path);
        } else if step == STORE_STEP {
            ui.setup.store_draft.set(ui.settings.get().store_path);
        }
    }
    ui.setup.step.set(target);
    if target == GAME_STEP
        && !ui.setup.auto_detected.get_untracked()
        && ui.setup.game_draft.get_untracked().trim().is_empty()
    {
        ui.setup.auto_detected.set(true);
        if let Some(path) = ui.detect_setup_game() {
            ui.setup.game_draft.set(path);
        }
    }
    if target == PROFILE_STEP || target == LAST_STEP {
        profile::inspect(ui);
    }
}

pub(super) fn skip(ui: &Ui) {
    if is_busy(ui) {
        return;
    }
    if let Err(error) = ui.mark_setup_completed() {
        ui.setup.error.set(error);
        return;
    }
    ui.setup.open.set(false);
    ui.setup.step.set(0);
    ui.setup.error.set(String::new());
    ui.notice.set(t!("notice.setup_finished"));
}

fn finish(ui: &Ui) {
    skip(ui);
}

fn browse(ui: &Ui) {
    let worker_ui = ui.clone();
    let picked = file_dialog().open_folder();
    ui.spawn_worker(async move {
        match picked.await {
            Ok(Some(path)) => {
                let text = path.display().to_string();
                worker_ui.setup.game_draft.set(text.clone());
                match worker_ui.save_setup_game(&text) {
                    Ok(()) => {
                        worker_ui
                            .setup
                            .game_draft
                            .set(worker_ui.settings.get().game_path);
                        worker_ui.setup.error.set(String::new());
                    }
                    Err(error) => worker_ui.setup.error.set(error),
                }
            }
            Ok(None) => {}
            Err(error) => worker_ui
                .setup
                .error
                .set(t!("wizard.game.dialog_unavailable", error = error)),
        }
    });
}

fn browse_store(ui: &Ui) {
    let ui = ui.clone();
    let picked = file_dialog().open_folder();
    ui.spawn_worker(async move {
        match picked.await {
            Ok(Some(path)) => {
                ui.setup.store_draft.set(path.display().to_string());
                ui.setup.store_error.set(String::new());
            }
            Ok(None) => {}
            Err(error) => ui
                .setup
                .store_error
                .set(t!("settings.store_picker_failed", error = error)),
        }
    });
}

fn reset_store(ui: &Ui) {
    ui.setup.store_draft.set(String::new());
    ui.setup.store_error.set(String::new());
}

fn detect(ui: &Ui) {
    match ui.detect_setup_game() {
        Some(path) => {
            ui.setup.game_draft.set(path);
            ui.setup.error.set(String::new());
        }
        None => ui.setup.error.set(t!("wizard.game.detect_failed")),
    }
}
