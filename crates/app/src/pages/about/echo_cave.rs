use std::hash::{BuildHasher, RandomState};
use std::sync::LazyLock;

use nsh_core::{JsonValue, LiveRegion, i18n::Translations, prelude::*};

use crate::app_state::Ui;
use crate::components::{button, fade_in, markdown, pix, scaled, wrap_row};
use crate::palette::*;

use super::ISSUES;

struct EchoPool {
    file: &'static str,
    json: &'static str,
    weight: usize,
    english_weight: usize,
}

const POOLS: [EchoPool; 4] = [
    EchoPool {
        file: "aosang.json",
        json: include_str!("echoes/aosang.json"),
        weight: 45,
        english_weight: 15,
    },
    EchoPool {
        file: "zh-memes.json",
        json: include_str!("echoes/zh-memes.json"),
        weight: 25,
        english_weight: 5,
    },
    EchoPool {
        file: "en-memes.json",
        json: include_str!("echoes/en-memes.json"),
        weight: 10,
        english_weight: 60,
    },
    EchoPool {
        file: "cuprum.json",
        json: include_str!("echoes/cuprum.json"),
        weight: 20,
        english_weight: 20,
    },
];

static ECHOES: LazyLock<[Vec<String>; POOLS.len()]> =
    LazyLock::new(|| POOLS.map(|pool| load_echoes(pool.file, pool.json)));

#[derive(Clone, Copy, PartialEq, Eq)]
struct Echo {
    pool: usize,
    index: usize,
}

pub(super) fn section(ui: &Ui) -> View {
    let z = ui.zoom;
    let current = signal(None::<Echo>);
    let translations = global::<Translations>();
    let enabled = ECHOES.iter().any(|pool| !pool.is_empty());
    let disclaimer_ui = ui.clone();
    let draw_button = button(
        &z,
        move || t!("about.echo_cave"),
        enabled,
        move || {
            let english = translations.with(|translations| {
                translations
                    .pick(locale_settings().languages.iter())
                    .is_none_or(|locale| locale.language() == "en")
            });
            current.update(|previous| *previous = next_echo(&ECHOES, *previous, english));
        },
    )
    .role(AccessibilityRole::Button)
    .accessibility_state(AccessibilityState {
        disabled: !enabled,
        ..AccessibilityState::default()
    });

    view()
        .flex_row()
        .w_full()
        .min_w(px(0.0))
        .bg(theme_color(SURFACE))
        .border(scaled(&z, 1.0))
        .border_color(theme_color(BORDER_DIM))
        .child(
            view()
                .w(scaled(&z, 3.0))
                .flex_shrink_0()
                .bg(theme_color(ACCENT)),
        )
        .child(
            view()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .gap(scaled(&z, 10.0))
                .p(scaled(&z, 12.0))
                .child(
                    wrap_row(&z, 8.0)
                        .justify_between()
                        .child(
                            pix(move || t!("about.echo_cave"), 13.0, TEXT, &z)
                                .role(AccessibilityRole::Header),
                        )
                        .child(draw_button),
                )
                .child(when(
                    move || current.with(Option::is_some),
                    move || {
                        view()
                            .w_full()
                            .p(scaled(&z, 10.0))
                            .bg(theme_color(BG))
                            .border(scaled(&z, 1.0))
                            .border_color(theme_color(BORDER_DIM))
                            .border_l(scaled(&z, 2.0))
                            .border_l_color(theme_color(WARN))
                            .bind_motion(&fade_in())
                            .child(
                                pix(
                                    move || {
                                        current.get().map_or("", |echo| {
                                            ECHOES[echo.pool][echo.index].as_str()
                                        })
                                    },
                                    12.0,
                                    TEXT,
                                    &z,
                                )
                                .accessibility_live_region(|| LiveRegion::Polite),
                            )
                    },
                ))
                .child(dynamic(move || {
                    markdown(
                        disclaimer_ui.clone(),
                        t!("about.echo_disclaimer", issues_url = ISSUES).into(),
                    )
                })),
        )
}

fn load_echoes(file: &str, json: &str) -> Vec<String> {
    let entries = match json.parse::<JsonValue>() {
        Ok(JsonValue::Array(entries)) => entries,
        Ok(_) => {
            log::warn!("pages/about/echoes/{file} must contain a JSON array");
            return Vec::new();
        }
        Err(error) => {
            log::warn!("Could not read pages/about/echoes/{file}: {error}");
            return Vec::new();
        }
    };

    let mut echoes = Vec::new();
    for entry in entries {
        if let JsonValue::String(line) = entry {
            let line = line.trim();
            if !line.is_empty() && !echoes.iter().any(|existing| existing == line) {
                echoes.push(line.to_owned());
            }
        }
    }
    echoes
}

fn next_echo(
    echoes: &[Vec<String>; POOLS.len()],
    previous: Option<Echo>,
    english: bool,
) -> Option<Echo> {
    let weights = std::array::from_fn(|pool| {
        let available = match echoes[pool].len() {
            0 => false,
            1 => previous.is_none_or(|last| last.pool != pool),
            _ => true,
        };
        match (available, english) {
            (false, _) => 0,
            (true, true) => POOLS[pool].english_weight,
            (true, false) => POOLS[pool].weight,
        }
    });
    let random = RandomState::new();
    let Some(pool) = choose_pool(weights, random.hash_one(0_u8) as usize) else {
        return previous;
    };

    let count = echoes[pool].len();
    let draw = random.hash_one(1_u8) as usize;
    let index = match previous {
        Some(last) if last.pool == pool => (last.index + 1 + draw % (count - 1)) % count,
        _ => draw % count,
    };
    Some(Echo { pool, index })
}

fn choose_pool(weights: [usize; POOLS.len()], draw: usize) -> Option<usize> {
    let total: usize = weights.iter().sum();
    if total == 0 {
        return None;
    }
    let mut ticket = draw % total;
    weights.iter().position(|&weight| {
        if ticket < weight {
            true
        } else {
            ticket -= weight;
            false
        }
    })
}
