use std::hash::{BuildHasher, RandomState};
use std::sync::LazyLock;

use nsh_core::{JsonValue, LiveRegion, i18n::Translations, prelude::*};

use crate::app_state::Ui;
use crate::components::{button, fade_in, markdown, pix, scaled};
use crate::palette::TEXT_MUTED;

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
    view()
        .flex_col()
        .gap(scaled(&z, 8.0))
        .child(
            view().flex_row().child(
                button(&z, "回声洞", enabled, move || {
                    let english = translations.with(|translations| {
                        translations
                            .pick(locale_settings().languages.iter())
                            .is_none_or(|locale| locale.language() == "en")
                    });
                    current.update(|previous| *previous = next_echo(&ECHOES, *previous, english));
                })
                .role(AccessibilityRole::Button)
                .accessibility_state(AccessibilityState {
                    disabled: !enabled,
                    ..AccessibilityState::default()
                }),
            ),
        )
        .child(when(
            move || current.with(Option::is_some),
            move || {
                pix(
                    move || {
                        current
                            .get()
                            .map_or("", |echo| ECHOES[echo.pool][echo.index].as_str())
                    },
                    12.0,
                    TEXT_MUTED,
                    &z,
                )
                .accessibility_live_region(|| LiveRegion::Polite)
                .bind_motion(&fade_in())
            },
        ))
        .child(dynamic(move || {
            markdown(
                disclaimer_ui.clone(),
                t!("about.echo_disclaimer", issues_url = ISSUES).into(),
            )
        }))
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
