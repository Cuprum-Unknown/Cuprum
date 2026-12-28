//! About page: README-inspired centered hero, flat-square metadata badges,
//! capability highlights, Echo Cave callout and credits.

use nsh_core::prelude::*;

use crate::app_state::Ui;
use crate::components::{
    button, choice_button, focus_ring, pix, pixel_icon, rise_in, scaled, wrap_row,
};
use crate::palette::*;
use crate::shell::icon_masks;

mod echo_cave;

const HERO_ICON: ImageAsset = asset!("branding/cuprum-package.png");
const REPOSITORY: &str = "https://github.com/Cuprum-Unknown/Cuprum";
const RELEASES: &str = "https://github.com/Cuprum-Unknown/Cuprum/releases";
const DOCS: &str = "https://github.com/Cuprum-Unknown/Cuprum-Docs";
const STORE: &str = "https://github.com/Cuprum-Unknown/Cuprum-Store";
const NEXUS_PAGE: &str = "https://www.nexusmods.com/scavprototype/mods/1653";
const ISSUES: &str = "https://github.com/Cuprum-Unknown/Cuprum/issues";
const LICENSE: &str = "https://www.gnu.org/licenses/agpl-3.0.html";

pub fn about(ui: &Ui) -> impl IntoElement {
    let z = ui.zoom;
    let column = view()
        .flex_col()
        .w_full()
        .max_w(scaled(&z, 760.0))
        .min_w(px(0.0))
        .gap(scaled(&z, 12.0))
        .child(hero_card(ui))
        .child(features_card(&z))
        .child(echo_cave::section(ui))
        .child(credits_card(&z));

    view()
        .flex_col()
        .flex_1()
        .w_full()
        .min_w(px(0.0))
        .items_center()
        .bind_motion(&rise_in())
        .child(column)
}

fn hero_card(ui: &Ui) -> View {
    let z = ui.zoom;
    let version = concat!("v", env!("CARGO_PKG_VERSION"));
    let releases_ui = ui.clone();
    let license_ui = ui.clone();

    view()
        .flex_col()
        .w_full()
        .min_w(px(0.0))
        .items_center()
        .gap(scaled(&z, 10.0))
        .px(scaled(&z, 16.0))
        .py(scaled(&z, 18.0))
        .bg(theme_color(SURFACE))
        .border(scaled(&z, 1.0))
        .border_color(theme_color(BORDER_DIM))
        .border_t(scaled(&z, 2.0))
        .border_t_color(theme_color(ACCENT))
        .child(
            image(HERO_ICON)
                .w(scaled(&z, 64.0))
                .h(scaled(&z, 64.0))
                .object_fit(ResizeMode::Contain),
        )
        .child(
            view()
                .flex_col()
                .items_center()
                .gap(scaled(&z, 4.0))
                .child(pix(move || t!("app.name"), 22.0, TEXT, &z).role(AccessibilityRole::Header))
                .child(
                    view()
                        .w(scaled(&z, 36.0))
                        .h(scaled(&z, 2.0))
                        .bg(theme_color(WARN)),
                ),
        )
        .child(
            view()
                .flex_col()
                .items_center()
                .gap(scaled(&z, 3.0))
                .child(pix(move || t!("about.tagline"), 13.0, TEXT, &z))
                .child(pix(move || t!("about.subtitle"), 11.0, TEXT_MUTED, &z)),
        )
        .child(
            wrap_row(&z, 6.0)
                .justify_center()
                .child(readme_badge(
                    &z,
                    move || t!("about.badge_version"),
                    version,
                    ACCENT,
                    ACCENT_SURFACE,
                    Some(Box::new(move || releases_ui.open_link(RELEASES))),
                ))
                .child(readme_badge(
                    &z,
                    move || t!("about.badge_status"),
                    "Alpha",
                    WARN,
                    SURFACE,
                    None,
                ))
                .child(readme_badge(
                    &z,
                    move || t!("about.badge_platform"),
                    "Windows | Linux",
                    ACCENT,
                    ACCENT_SURFACE,
                    None,
                ))
                .child(readme_badge(
                    &z,
                    move || t!("about.badge_license"),
                    "AGPL-3.0-or-later",
                    TEXT,
                    SURFACE,
                    Some(Box::new(move || license_ui.open_link(LICENSE))),
                )),
        )
        .child(
            view()
                .w_full()
                .h(scaled(&z, 1.0))
                .bg(theme_color(BORDER_DIM)),
        )
        .child(
            wrap_row(&z, 6.0)
                .justify_center()
                .child(link_button(ui, "about.repository", REPOSITORY, &z))
                .child(link_button(ui, "about.docs", DOCS, &z))
                .child(link_button(ui, "about.store", STORE, &z))
                .child(static_link_button(ui, "Nexus Mods", NEXUS_PAGE, &z))
                .child(link_button(ui, "about.report_issues", ISSUES, &z))
                .child(link_button(ui, "about.license_link", LICENSE, &z)),
        )
}

fn readme_badge(
    z: &Signal<u8>,
    label: impl Fn() -> String + 'static,
    value: &'static str,
    value_fg: ColorRole,
    value_bg: ColorRole,
    on_press: Option<Box<dyn Fn() + 'static>>,
) -> View {
    let badge = view()
        .flex_row()
        .items_center()
        .border(scaled(z, 1.0))
        .border_color(theme_color(BORDER_DIM))
        .child(
            pix(label, 10.0, TEXT_MUTED, z)
                .px(scaled(z, 6.0))
                .py(scaled(z, 2.0))
                .bg(theme_color(SURFACE_RAISED)),
        )
        .child(
            pix(value, 10.0, value_fg, z)
                .px(scaled(z, 6.0))
                .py(scaled(z, 2.0))
                .bg(theme_color(value_bg)),
        );
    if let Some(action) = on_press {
        badge
            .cursor(Cursor::Pointer)
            .focusable(true)
            .focus_visible(focus_ring(z))
            .role(AccessibilityRole::Link)
            .hover(|s| s.border_color(theme_color(ACCENT)))
            .on_press(action)
    } else {
        badge
    }
}

fn features_card(z: &Signal<u8>) -> View {
    const ITEMS: [([u8; 8], &str, &str); 5] = [
        (
            icon_masks::NEXUS,
            "about.feat_browse_title",
            "about.feat_browse_desc",
        ),
        (
            icon_masks::REMOTE,
            "about.feat_install_title",
            "about.feat_install_desc",
        ),
        (
            icon_masks::LOCAL,
            "about.feat_maintain_title",
            "about.feat_maintain_desc",
        ),
        (
            icon_masks::MULTIPLAYER,
            "about.feat_mp_title",
            "about.feat_mp_desc",
        ),
        (
            icon_masks::SETTINGS,
            "about.feat_theme_title",
            "about.feat_theme_desc",
        ),
    ];

    let mut grid = view().flex_row().flex_wrap().gap(scaled(z, 8.0));
    for (icon, title_key, desc_key) in ITEMS {
        grid = grid.child(
            view()
                .flex_col()
                .flex_1()
                .basis(scaled(z, 210.0))
                .min_w(px(0.0))
                .max_w(percentage(1.0))
                .gap(scaled(z, 4.0))
                .p(scaled(z, 10.0))
                .bg(theme_color(SURFACE_RAISED))
                .border(scaled(z, 1.0))
                .border_color(theme_color(BORDER_DIM))
                .child(
                    view()
                        .flex_row()
                        .items_center()
                        .gap(scaled(z, 6.0))
                        .child(pixel_icon(icon, theme_color(ACCENT), z))
                        .child(pix(move || t!(title_key), 12.0, TEXT, z)),
                )
                .child(pix(move || t!(desc_key), 11.0, TEXT_MUTED, z)),
        );
    }

    section_card(
        z,
        ACCENT,
        "about.features_title",
        view()
            .flex_col()
            .min_w(px(0.0))
            .gap(scaled(z, 10.0))
            .child(pix(move || t!("about.features_lead"), 11.0, TEXT_MUTED, z))
            .child(grid),
    )
}

fn credits_card(z: &Signal<u8>) -> View {
    let z = *z;
    let note_open = signal(false);

    section_card(
        &z,
        BORDER,
        "about.credits_title",
        view()
            .flex_col()
            .min_w(px(0.0))
            .gap(scaled(&z, 8.0))
            .child(pix(move || t!("about.credits_body"), 11.0, TEXT_MUTED, &z))
            .child(
                view()
                    .flex_col()
                    .gap(scaled(&z, 3.0))
                    .pt(scaled(&z, 6.0))
                    .border_t(scaled(&z, 1.0))
                    .border_t_color(theme_color(BORDER_DIM))
                    .child(pix(move || t!("about.license_note"), 10.0, TEXT_DIM, &z))
                    .child(pix(move || t!("about.disclaimer"), 10.0, TEXT_DIM, &z)),
            )
            .child(
                view()
                    .flex_col()
                    .items_start()
                    .gap(scaled(&z, 6.0))
                    .pt(scaled(&z, 4.0))
                    .child(
                        choice_button(
                            &z,
                            move || t!("about.dev_note_toggle"),
                            move || note_open.get(),
                            move || note_open.update(|open| *open = !*open),
                        )
                        .accessibility_state(move || AccessibilityState {
                            expanded: Some(note_open.get()),
                            ..AccessibilityState::default()
                        }),
                    )
                    .child(when(
                        move || note_open.get(),
                        move || {
                            view()
                                .w_full()
                                .p(scaled(&z, 10.0))
                                .bg(theme_color(SURFACE_RAISED))
                                .border(scaled(&z, 1.0))
                                .border_color(theme_color(BORDER_DIM))
                                .child(pix(move || t!("about.dev_note_body"), 11.0, TEXT_MUTED, &z))
                        },
                    )),
            ),
    )
}

fn section_card(z: &Signal<u8>, accent: ColorRole, title_key: &'static str, body: View) -> View {
    view()
        .flex_col()
        .w_full()
        .min_w(px(0.0))
        .gap(scaled(z, 10.0))
        .p(scaled(z, 12.0))
        .bg(theme_color(SURFACE))
        .border(scaled(z, 1.0))
        .border_color(theme_color(BORDER_DIM))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(scaled(z, 6.0))
                .child(
                    view()
                        .w(scaled(z, 3.0))
                        .h(scaled(z, 12.0))
                        .flex_shrink_0()
                        .bg(theme_color(accent)),
                )
                .child(pix(move || t!(title_key), 13.0, TEXT, z).role(AccessibilityRole::Header)),
        )
        .child(body)
}

fn link_button(ui: &Ui, key: &'static str, url: &'static str, z: &Signal<u8>) -> impl IntoElement {
    let ui = ui.clone();
    button(z, move || t!(key), true, move || ui.open_link(url)).role(AccessibilityRole::Link)
}

fn static_link_button(
    ui: &Ui,
    label: &'static str,
    url: &'static str,
    z: &Signal<u8>,
) -> impl IntoElement {
    let ui = ui.clone();
    button(z, label, true, move || ui.open_link(url)).role(AccessibilityRole::Link)
}
