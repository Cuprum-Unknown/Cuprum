//! Pixel-scaled widgets and motion helpers shared by app views.

use nsh_base::{Input, MenuElement, MenuItemElement, input, menu, menu_item};
use nsh_core::element::{Dialog, FontAsset, StyleRefinement};
use nsh_core::prelude::*;

use super::fx::{PRESS_SHIFT, states};
use crate::palette::*;

pub const PIXEL_FONT: FontAsset = asset!("fonts/fusion-pixel-12px-proportional-zh_hans.ttf");

pub fn scaled(zoom: &Signal<u8>, base: f32) -> impl Fn() -> Points + Clone + use<> {
    let zoom = *zoom;
    move || px(base * zoom.get() as f32)
}

pub fn focus_ring(zoom: &Signal<u8>) -> impl FnOnce(StyleRefinement) -> StyleRefinement + use<> {
    let zoom = *zoom;
    move |style| {
        style
            .ring_inset()
            .ring(move || px(if zoom.get() == 3 { 3.0 } else { 2.0 }))
            .ring_color(theme_color(ACCENT))
    }
}

pub fn pix(
    s: impl IntoReactive<SharedString>,
    base: f32,
    color: ColorRole,
    zoom: &Signal<u8>,
) -> Text {
    pix_c(s, base, theme_color(color), zoom)
}

pub fn pix_c(
    s: impl IntoReactive<SharedString>,
    base: f32,
    color: impl IntoReactive<AdaptiveColor>,
    zoom: &Signal<u8>,
) -> Text {
    text(s)
        .text_size(scaled(zoom, base))
        .line_height(scaled(zoom, base * 4.0 / 3.0))
        .font_family(PIXEL_FONT.family)
        .text_color(color)
}

pub fn pixel_icon(
    mask: [u8; 8],
    color: impl IntoReactive<AdaptiveColor> + Clone,
    zoom: &Signal<u8>,
) -> View {
    let mut icon = view()
        .w(scaled(zoom, 12.0))
        .h(scaled(zoom, 12.0))
        .flex_shrink_0();
    for (y, row) in mask.into_iter().enumerate() {
        let mut x = 0;
        while x < 8 {
            if row & (0x80 >> x) == 0 {
                x += 1;
                continue;
            }
            let start = x;
            while x < 8 && row & (0x80 >> x) != 0 {
                x += 1;
            }
            icon = icon.child(
                view()
                    .absolute()
                    .left(scaled(zoom, 2.0 + start as f32))
                    .top(scaled(zoom, 2.0 + y as f32))
                    .w(scaled(zoom, (x - start) as f32))
                    .h(scaled(zoom, 1.0))
                    .bg(color.clone()),
            );
        }
    }
    icon
}

/// Multi-select controls keep their hit area independent of the pixel glyph.
pub fn check_cell(
    z: &Signal<u8>,
    label: impl IntoReactive<SharedString>,
    checked: impl Fn() -> nsh_core::Checked + Copy + 'static,
    press: impl Fn(bool) + 'static,
) -> View {
    use nsh_core::Checked;
    let z = *z;
    view()
        .role(AccessibilityRole::Checkbox)
        .label(label)
        .accessibility_state(move || AccessibilityState {
            checked: Some(checked()),
            ..Default::default()
        })
        .focusable(true)
        .focus_visible(focus_ring(&z))
        .cursor(Cursor::Pointer)
        .w(scaled(&z, 22.))
        .h(scaled(&z, 22.))
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .hover(|s| s.bg(theme_color(ACCENT_PRESS)))
        .on_press(move |event: &nsh_core::PressEvent| press(event.modifiers.shift))
        .child(
            view()
                .w(scaled(&z, 14.))
                .h(scaled(&z, 14.))
                .items_center()
                .justify_center()
                .border(scaled(&z, 1.))
                .border_color(theme_color_with(move || {
                    if checked() == Checked::False {
                        BORDER
                    } else {
                        ACCENT
                    }
                }))
                .bg(theme_color(BG))
                .child(dynamic(move || {
                    let glyph = match checked() {
                        Checked::True => [0, 1, 3, 6, 204, 120, 48, 0],
                        Checked::Mixed => [0, 0, 0, 126, 126, 0, 0, 0],
                        Checked::False => [0; 8],
                    };
                    pixel_icon(glyph, theme_color(ACCENT), &z)
                })),
        )
}

pub fn meter(z: &Signal<u8>, fraction: f32, color: ColorRole) -> View {
    let mut bar = view()
        .flex_row()
        .w_full()
        .h(scaled(z, 5.))
        .gap(scaled(z, 1.));
    for i in 0..16 {
        let part = (fraction * 16. - i as f32).clamp(0., 1.);
        bar = bar.child(
            view()
                .flex_1()
                .h_full()
                .bg(theme_color(BORDER_DIM))
                .child(view().w(relative(part)).h_full().bg(theme_color(color))),
        );
    }
    bar
}

pub fn panel(
    zoom: &Signal<u8>,
    title: impl IntoReactive<SharedString>,
    body: impl IntoElement,
) -> View {
    let z = *zoom;
    view()
        .flex_col()
        .min_w(px(0.0))
        .bg(theme_color(SURFACE))
        .border(scaled(&z, 1.0))
        .border_color(theme_color(BORDER_DIM))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(scaled(&z, 6.))
                .px(scaled(&z, 8.))
                .py(scaled(&z, 4.))
                .bg(theme_color(SURFACE_RAISED))
                .border_b(scaled(&z, 1.))
                .border_b_color(theme_color(BORDER_DIM))
                .child(
                    view()
                        .w(scaled(&z, 3.))
                        .h(scaled(&z, 10.))
                        .flex_shrink_0()
                        .bg(theme_color(ACCENT)),
                )
                .child(pix(title, 12., TEXT, &z).flex_1().min_w(px(0.0))),
        )
        .child(
            view()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .p(scaled(&z, 9.0))
                .child(body),
        )
}

/// Wrapping horizontal row bounded to its parent width so nested rows still wrap
/// under NSH's `flex_shrink: 0` default.
pub fn wrap_row(zoom: &Signal<u8>, gap: f32) -> View {
    view()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(scaled(zoom, gap))
        .max_w(percentage(1.0))
}

pub fn confirmation_dialog(
    z: &Signal<u8>,
    title: impl IntoReactive<SharedString> + Clone,
    body: View,
) -> Dialog {
    nsh_base::dialog()
        .animation(nsh_core::ModalAnimation::None)
        .role(AccessibilityRole::AlertDialog)
        .label(title.clone())
        .close_on_escape(false)
        .close_on_backdrop_press(false)
        .child(
            view()
                .size_full()
                .bg(rgba(0x000000CC))
                .bind_motion(&fade_in())
                .items_center()
                .justify_center()
                .child(
                    panel(z, title, body)
                        .w(scaled(z, 460.0))
                        .max_w(percentage(0.9))
                        .bind_motion(&rise_in()),
                ),
        )
}

pub fn text_input(zoom: &Signal<u8>) -> Input {
    input()
        .font_family(PIXEL_FONT.family)
        .text_size(scaled(zoom, 12.0))
        .h(scaled(zoom, 24.0))
        .px(scaled(zoom, 6.0))
        .bg(theme_color_with(|| if is_patina() { SURFACE } else { BG }))
        .border(scaled(zoom, 1.0))
        .border_color(theme_color_with(control_edge))
        .text_color(theme_color(TEXT))
}

fn control_surface() -> ColorRole {
    if is_patina() { SURFACE } else { SURFACE_RAISED }
}

fn button_frame(z: &Signal<u8>, label: Text) -> Text {
    label
        .px(scaled(z, 7.0))
        .py(scaled(z, 3.0))
        .bg(theme_color_with(control_surface))
        .border(scaled(z, 1.0))
        .flex_shrink_0()
        .max_w(percentage(1.0))
}

pub fn action_menu(z: &Signal<u8>, label: impl IntoReactive<SharedString>) -> MenuElement {
    let z = *z;
    menu()
        .align(Align::End)
        .offset(scaled(&z, 4.0))
        .popup_style(move |s| {
            s.bg(theme_color_with(control_surface))
                .border(scaled(&z, 1.0))
                .border_color(theme_color(BORDER))
        })
        .trigger(
            button(&z, label, false, || {})
                .text_color(theme_color(TEXT))
                .border_color(theme_color_with(control_edge)),
        )
}

pub fn action_menu_item(z: &Signal<u8>) -> MenuItemElement {
    menu_item()
        .px(scaled(z, 8.0))
        .py(scaled(z, 5.0))
        .hover(|s| s.bg(theme_color(ACCENT_PRESS)))
        .focus(|s| s.bg(theme_color(ACCENT_PRESS)))
        .focus_visible(focus_ring(z))
}

pub fn choice_button(
    z: &Signal<u8>,
    label: impl IntoReactive<SharedString>,
    selected: impl Fn() -> bool + Clone + 'static,
    on_press: impl Fn() + 'static,
) -> Text {
    styled_choice(ChoiceStyle::Plain, z, label, selected, on_press)
}

#[derive(Clone, Copy)]
pub(crate) enum ChoiceStyle {
    Plain,
    Setting,
    Category,
}

impl ChoiceStyle {
    fn colors(self, selected: bool) -> (ColorRole, ColorRole) {
        let fill = match (self, is_patina(), selected) {
            (Self::Category, _, true) | (_, true, true) => ACCENT_SURFACE,
            (Self::Category, _, false) => SURFACE,
            (Self::Setting, true, false) => SURFACE_RAISED,
            _ => control_surface(),
        };
        let edge = if is_patina() && !matches!(self, Self::Category) {
            fill
        } else if selected && !is_patina() {
            ACCENT
        } else {
            BORDER_DIM
        };
        (fill, edge)
    }
}

pub fn styled_choice(
    style: ChoiceStyle,
    z: &Signal<u8>,
    label: impl IntoReactive<SharedString>,
    selected: impl Fn() -> bool + Clone + 'static,
    on_press: impl Fn() + 'static,
) -> Text {
    let color = selected.clone();
    let border = selected.clone();
    let fill = selected.clone();
    let underline = selected.clone();
    let hover = selected.clone();
    let label = pix_c(
        label,
        12.0,
        theme_color_with(move || if color() { ACCENT } else { TEXT_MUTED }),
        z,
    );
    states(button_frame(z, label))
        .bg(theme_color_with(move || style.colors(fill()).0))
        .border_color(theme_color_with(move || style.colors(border()).1))
        .border_b_color(theme_color_with(move || {
            if underline() {
                ACCENT
            } else {
                style.colors(false).1
            }
        }))
        .hover(move |s| {
            s.bg(theme_color_with(move || {
                if !is_patina() {
                    ACCENT_SURFACE
                } else if hover() {
                    ACCENT_PRESS
                } else {
                    BG
                }
            }))
        })
        .focus_visible(focus_ring(z))
        .active(|s| s.translate_y(px(PRESS_SHIFT)))
        .cursor(Cursor::Pointer)
        .accessibility_state(move || AccessibilityState {
            selected: selected(),
            ..AccessibilityState::default()
        })
        .on_press(on_press)
}

pub fn button(
    zoom: &Signal<u8>,
    label: impl IntoReactive<SharedString>,
    enabled: bool,
    on_press: impl Fn() + 'static,
) -> Text {
    let z = *zoom;
    let mut button = states(
        button_frame(
            &z,
            pix(label, 12.0, if enabled { TEXT } else { TEXT_DIM }, &z),
        )
        .border_color(theme_color_with(move || {
            if enabled { control_edge() } else { BORDER_DIM }
        })),
    );
    if enabled {
        button = button
            .hover(|s| {
                s.bg(theme_color(ACCENT_SURFACE))
                    .border_color(theme_color(ACCENT))
            })
            .focus_visible(focus_ring(&z))
            .active(|s| {
                s.bg(theme_color(ACCENT_PRESS))
                    .text_color(theme_color(TEXT))
                    .translate_y(px(PRESS_SHIFT))
            })
            .cursor(Cursor::Pointer)
            .on_press(on_press);
    }
    button
}

pub fn primary_button(
    zoom: &Signal<u8>,
    label: impl IntoReactive<SharedString>,
    enabled: bool,
    on_press: impl Fn() + 'static,
) -> Text {
    let control = button(zoom, label, enabled, on_press);
    if !enabled {
        return control;
    }
    control
        .bg(theme_color_with(|| {
            if is_patina() { WARN } else { ACCENT_SURFACE }
        }))
        .border_color(theme_color_with(|| if is_patina() { WARN } else { ACCENT }))
        .text_color(theme_color_with(
            || if is_patina() { SURFACE } else { ACCENT },
        ))
        .hover(|s| {
            s.bg(theme_color_with(|| {
                if is_patina() { TEXT } else { ACCENT_PRESS }
            }))
            .border_color(theme_color_with(|| if is_patina() { TEXT } else { ACCENT }))
        })
        .focus_visible(|s| {
            s.ring_color(theme_color_with(
                || if is_patina() { SURFACE } else { ACCENT },
            ))
        })
}

pub fn danger_button(
    zoom: &Signal<u8>,
    label: impl IntoReactive<SharedString>,
    enabled: bool,
    on_press: impl Fn() + 'static,
) -> Text {
    let z = *zoom;
    let mut button = states(
        button_frame(
            &z,
            pix(label, 12.0, if enabled { DANGER } else { TEXT_DIM }, &z),
        )
        .border_color(if enabled {
            theme_color(DANGER)
        } else {
            theme_color(BORDER_DIM)
        }),
    );
    if enabled {
        button = button
            .focus_visible(focus_ring(&z))
            .hover(|s| s.bg(theme_color(DANGER)).text_color(theme_color(BG)))
            .active(|s| {
                s.bg(theme_color(DANGER))
                    .text_color(theme_color(BG))
                    .translate_y(px(PRESS_SHIFT))
            })
            .cursor(Cursor::Pointer)
            .on_press(on_press);
    }
    button
}

pub fn rise_in() -> Motion {
    motion().entering(MotionPreset::FadeInUp)
}

pub fn fade_in() -> Motion {
    motion().entering(MotionPreset::FadeIn)
}

pub fn spinner(zoom: &Signal<u8>) -> View {
    let z = *zoom;
    let mut dots = view().flex_row().items_center().gap(scaled(&z, 2.0));
    for step in 0..4 {
        dots = dots.child(
            view()
                .w(scaled(&z, 3.0))
                .h(scaled(&z, 3.0))
                .bg(theme_color(ACCENT))
                .animation(
                    KeyframeAnimation::new(Keyframes::Pulse)
                        .duration(640.0)
                        .delay(step as f32 * 120.0)
                        .frame_rate(20.0),
                ),
        );
    }
    dots
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_core::{MountItem, NodeId};
    use std::collections::HashMap;

    fn assert_no_horizontal_overflow(
        root: &nsh_core::element::Root,
        viewport_w: f32,
        viewport_h: f32,
    ) {
        let mut core = nsh_core::Core::new(
            nsh_core::ApproxTextEngine,
            size(px(viewport_w), px(viewport_h)),
        );
        core.mount_root(root);
        let batch = core.commit().expect("initial mount batch");
        let mut parents: HashMap<NodeId, NodeId> = HashMap::new();
        let mut frames: HashMap<NodeId, Bounds<Points>> = HashMap::new();
        for item in batch.items {
            match item {
                MountItem::Insert { parent, child, .. } => {
                    parents.insert(child, parent);
                }
                MountItem::Frame { id, frame } => {
                    frames.insert(id, frame);
                }
                MountItem::Overflow {
                    id,
                    extent: Some(extent),
                } => {
                    if let Some(frame) = frames.get(&id) {
                        assert!(
                            extent.origin.x.0 >= -0.5
                                && extent.origin.x.0 + extent.size.width.0
                                    <= frame.size.width.0 + 0.5,
                            "node {id:?} overflowed horizontally: extent={extent:?}, frame={frame:?}"
                        );
                    }
                }
                _ => {}
            }
        }
        assert!(!frames.is_empty(), "expected laid out frames");
        let mut checked = 0usize;
        for (&child, &parent) in &parents {
            let (Some(child_frame), Some(parent_frame)) = (frames.get(&child), frames.get(&parent))
            else {
                continue;
            };
            checked += 1;
            let right = child_frame.origin.x.0 + child_frame.size.width.0;
            assert!(
                right <= parent_frame.size.width.0 + 0.5,
                "child {child:?} (x={}, w={}) exceeded parent {parent:?} width {}",
                child_frame.origin.x.0,
                child_frame.size.width.0,
                parent_frame.size.width.0,
            );
        }
        assert!(checked > 0, "expected parent-child pairs to verify");
    }

    #[component]
    fn NarrowWrapProbe() -> impl IntoElement {
        let z = signal(2u8);
        view()
            .flex_col()
            .size_full()
            .gap(scaled(&z, 8.0))
            .child(
                wrap_row(&z, 12.0)
                    .justify_between()
                    .p(scaled(&z, 16.0))
                    .child(
                        view()
                            .flex_col()
                            .min_w(px(0.0))
                            .max_w(percentage(1.0))
                            .child(pix("Casualties: Unknown", 20.0, TEXT, &z))
                            .child(pix("Game folder configured.", 11.0, TEXT_MUTED, &z)),
                    )
                    .child(
                        wrap_row(&z, 8.0)
                            .child(button(&z, "Launch Game", true, || {}))
                            .child(button(&z, "Multiplayer", true, || {})),
                    ),
            )
            .child(
                view()
                    .flex_row()
                    .flex_wrap()
                    .gap(scaled(&z, 12.0))
                    .child(
                        view()
                            .flex_col()
                            .flex_1()
                            .basis(scaled(&z, 220.0))
                            .min_w(px(0.0))
                            .max_w(percentage(1.0))
                            .p(scaled(&z, 12.0))
                            .child(button(&z, "Create a very long host button", true, || {})),
                    )
                    .child(
                        view()
                            .flex_col()
                            .flex_1()
                            .basis(scaled(&z, 220.0))
                            .min_w(px(0.0))
                            .max_w(percentage(1.0))
                            .p(scaled(&z, 12.0))
                            .child(button(&z, "Join room", true, || {})),
                    ),
            )
    }

    #[test]
    fn wrap_row_buttons_and_basis_cards_stay_within_narrow_viewports() {
        let root = nsh_core::element::Root::of::<NarrowWrapProbe>();
        assert_no_horizontal_overflow(&root, 231.0, 600.0);
        assert_no_horizontal_overflow(&root, 140.0, 600.0);
        assert_no_horizontal_overflow(&root, 800.0, 600.0);
    }

    #[test]
    fn patina_distinguishes_settings_from_plain_tabs() {
        let runtime = nsh_core::element::reactive::Runtime::default();
        let _entered = runtime.enter();
        apply_theme(Theme::Patina.palette(None));
        assert!(ChoiceStyle::Setting.colors(false) == (SURFACE_RAISED, SURFACE_RAISED));
        assert!(ChoiceStyle::Category.colors(false) == (SURFACE, BORDER_DIM));
        assert!(ChoiceStyle::Plain.colors(false) == (SURFACE, SURFACE));
        assert!(ChoiceStyle::Setting.colors(true).0 == ACCENT_SURFACE);

        apply_theme(Theme::Copper.palette(None));
        assert!(ChoiceStyle::Setting.colors(false) == ChoiceStyle::Plain.colors(false));
        assert!(ChoiceStyle::Category.colors(true) == (ACCENT_SURFACE, ACCENT));
    }
}
