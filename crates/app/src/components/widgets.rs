//! Pixel-scaled 1-bit console widgets shared by app views.

use std::sync::OnceLock;

use nsh_base::{Input, MenuElement, MenuItemElement, input, menu, menu_item};
use nsh_core::element::{Dialog, FontAsset, StyleRefinement, shaders_available};
use nsh_core::prelude::*;

use super::fx::PRESS_SHIFT;
use super::shaders::dither_backdrop_shader;
use crate::palette::*;

pub const PIXEL_FONT: FontAsset = asset!("fonts/fusion-pixel-12px-proportional-zh_hans.woff2");
pub const LATIN_BODY_FONT: FontAsset = asset!("fonts/terminus-bold-latin.woff2");
pub const LATIN_DISPLAY_FONT: FontAsset = asset!("fonts/cuprum-display.woff2");

/// Console body font stack: crisp Terminus Bold Latin with Fusion Pixel 12px CJK fallback.
pub fn body_font_family() -> &'static str {
    static STACK: OnceLock<String> = OnceLock::new();
    STACK
        .get_or_init(|| format!("{}, {}", LATIN_BODY_FONT.family, PIXEL_FONT.family))
        .as_str()
}

/// Display/heading font stack: chunky Jersey 10 Latin with Fusion Pixel 12px CJK fallback.
pub fn display_font_family() -> &'static str {
    static STACK: OnceLock<String> = OnceLock::new();
    STACK
        .get_or_init(|| format!("{}, {}", LATIN_DISPLAY_FONT.family, PIXEL_FONT.family))
        .as_str()
}

pub fn scaled(zoom: &Signal<u8>, base: f32) -> impl Fn() -> Points + Clone + use<> {
    let zoom = *zoom;
    move || px(base * zoom.get() as f32)
}

/// Crisp 2px minimum console border width (2px at 1x/2x, 3px at 3x).
pub fn border_w(zoom: &Signal<u8>) -> impl Fn() -> Points + Clone + use<> {
    let zoom = *zoom;
    move || px(f32::from(zoom.get()).max(2.0))
}

/// High-contrast outer focus ring so solid orange/white fills never swallow keyboard focus.
pub fn focus_ring(zoom: &Signal<u8>) -> impl FnOnce(StyleRefinement) -> StyleRefinement + use<> {
    let zoom = *zoom;
    move |style| {
        style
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
    let family = if base >= 14.0 {
        display_font_family()
    } else {
        body_font_family()
    };
    text(s)
        .text_size(scaled(zoom, base))
        .line_height(scaled(zoom, base * 4.0 / 3.0))
        .font_family(family)
        .text_color(color)
}

pub fn pix_display(
    s: impl IntoReactive<SharedString>,
    base: f32,
    color: ColorRole,
    zoom: &Signal<u8>,
) -> Text {
    text(s)
        .text_size(scaled(zoom, base))
        .line_height(scaled(zoom, base * 4.0 / 3.0))
        .font_family(display_font_family())
        .text_color(theme_color(color))
}

/// Renders a crisp 8x8 1-bit pixel bitmap inside a 12x12 logical pixel box.
pub fn pixel_icon(
    mask: [u8; 8],
    color: impl IntoReactive<AdaptiveColor> + Clone,
    zoom: &Signal<u8>,
) -> View {
    pixel_icon_rows(
        mask.into_iter().map(|row| u16::from(row) << 8),
        8,
        12.0,
        2.0,
        color,
        zoom,
    )
}

/// Renders a 16x16 1-bit hard pixel icon dynamically tinted by any reactive color token.
pub fn pixel_icon_16(
    mask: [u16; 16],
    color: impl IntoReactive<AdaptiveColor> + Clone,
    zoom: &Signal<u8>,
) -> View {
    pixel_icon_rows(mask, 16, 16.0, 0.0, color, zoom)
}

fn pixel_icon_rows(
    rows: impl IntoIterator<Item = u16>,
    width: usize,
    box_size: f32,
    offset: f32,
    color: impl IntoReactive<AdaptiveColor> + Clone,
    zoom: &Signal<u8>,
) -> View {
    let mut icon = view()
        .w(scaled(zoom, box_size))
        .h(scaled(zoom, box_size))
        .flex_shrink_0();
    for (y, row) in rows.into_iter().enumerate() {
        let mut x = 0;
        while x < width {
            if row & (0x8000 >> x) == 0 {
                x += 1;
                continue;
            }
            let start = x;
            while x < width && row & (0x8000 >> x) != 0 {
                x += 1;
            }
            icon = icon.child(
                view()
                    .absolute()
                    .left(scaled(zoom, offset + start as f32))
                    .top(scaled(zoom, offset + y as f32))
                    .w(scaled(zoom, (x - start) as f32))
                    .h(scaled(zoom, 1.0))
                    .bg(color.clone()),
            );
        }
    }
    icon
}

/// Multi-select pixel checkbox: solid square / partial bar / empty box, keeping full hit area.
pub fn check_cell(
    z: &Signal<u8>,
    label: impl IntoReactive<SharedString>,
    checked: impl Fn() -> nsh_core::Checked + Clone + 'static,
    press: impl Fn(bool) + 'static,
) -> View {
    use nsh_core::Checked;
    let z = *z;
    let checked_a11y = checked.clone();
    let checked_border = checked.clone();
    view()
        .role(AccessibilityRole::Checkbox)
        .label(label)
        .accessibility_state(move || AccessibilityState {
            checked: Some(checked_a11y()),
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
        .hover(|s| s.bg(theme_color(SURFACE_RAISED)))
        .on_press(move |event: &nsh_core::PressEvent| press(event.modifiers.shift))
        .child(
            view()
                .w(scaled(&z, 14.))
                .h(scaled(&z, 14.))
                .items_center()
                .justify_center()
                .border(scaled(&z, 1.))
                .border_color(theme_color_with(move || {
                    if checked_border() == Checked::False {
                        BORDER_DIM
                    } else {
                        ACCENT
                    }
                }))
                .bg(theme_color(BG))
                .child(dynamic(move || match checked() {
                    Checked::True => view()
                        .w(scaled(&z, 8.))
                        .h(scaled(&z, 8.))
                        .bg(theme_color(ACCENT)),
                    Checked::Mixed => view()
                        .w(scaled(&z, 8.))
                        .h(scaled(&z, 2.))
                        .bg(theme_color(ACCENT)),
                    Checked::False => view().w(px(0.)).h(px(0.)),
                })),
        )
}

/// 12-segment discrete solid block progress meter (`[██████░░░░░░]`).
pub fn meter(z: &Signal<u8>, fraction: f32, color: ColorRole) -> View {
    const SEGMENTS: usize = 12;
    let filled = ((fraction.clamp(0.0, 1.0) * SEGMENTS as f32).round() as usize).min(SEGMENTS);
    let mut bar = view()
        .flex_row()
        .w_full()
        .h(scaled(z, 6.))
        .gap(scaled(z, 2.));
    for i in 0..SEGMENTS {
        bar = bar.child(view().flex_1().h_full().bg(theme_color(if i < filled {
            color
        } else {
            DIVIDER
        })));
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
        .border(border_w(&z))
        .border_color(theme_color(BORDER))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(scaled(&z, 6.))
                .px(scaled(&z, 8.))
                .py(scaled(&z, 5.))
                .bg(theme_color(SURFACE))
                .border_b(border_w(&z))
                .border_b_color(theme_color(BORDER_DIM))
                .child(
                    view()
                        .w(scaled(&z, 3.))
                        .h(scaled(&z, 10.))
                        .flex_shrink_0()
                        .bg(theme_color(ACCENT)),
                )
                .child(pix_display(title, 12., TEXT, &z).flex_1().min_w(px(0.0))),
        )
        .child(
            view()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .p(scaled(&z, 10.0))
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

/// Centered alert dialog with WGSL 2x2 pixel dithering backdrop (falls back when shaders unavailable).
pub fn confirmation_dialog(
    z: &Signal<u8>,
    title: impl IntoReactive<SharedString> + Clone,
    body: View,
) -> Dialog {
    let content = panel(z, title.clone(), body)
        .w(scaled(z, 460.0))
        .max_w(percentage(0.9));
    let backdrop: AnyElement = if shaders_available()
        && let Some(program) = dither_backdrop_shader()
    {
        shader()
            .source(program)
            .size_full()
            .items_center()
            .justify_center()
            .child(content)
            .into_element()
    } else {
        view()
            .size_full()
            .bg(rgba(0x000000CC))
            .items_center()
            .justify_center()
            .child(content)
            .into_element()
    };
    nsh_base::dialog()
        .animation(nsh_core::ModalAnimation::None)
        .role(AccessibilityRole::AlertDialog)
        .label(title)
        .close_on_escape(false)
        .close_on_backdrop_press(false)
        .child(backdrop)
}

pub fn text_input(zoom: &Signal<u8>) -> Input {
    input()
        .font_family(body_font_family())
        .text_size(scaled(zoom, 12.0))
        .h(scaled(zoom, 24.0))
        .px(scaled(zoom, 6.0))
        .bg(theme_color(BG))
        .border(border_w(zoom))
        .border_color(theme_color(BORDER_DIM))
        .focus(|s| s.border_color(theme_color(ACCENT)))
        .text_color(theme_color(TEXT))
}

fn button_frame(z: &Signal<u8>, label: Text) -> Text {
    label
        .px(scaled(z, 8.0))
        .py(scaled(z, 4.0))
        .bg(theme_color(SURFACE))
        .border(border_w(z))
        .flex_shrink_0()
        .max_w(percentage(1.0))
}

pub fn action_menu(z: &Signal<u8>, label: impl IntoReactive<SharedString>) -> MenuElement {
    let z = *z;
    menu()
        .align(Align::End)
        .offset(scaled(&z, 4.0))
        .popup_style(move |s| {
            s.bg(theme_color(SURFACE))
                .border(border_w(&z))
                .border_color(theme_color(BORDER))
        })
        .trigger(
            button(&z, label, false, || {})
                .text_color(theme_color(TEXT))
                .border_color(theme_color(BORDER_DIM)),
        )
}

pub fn action_menu_item(z: &Signal<u8>) -> MenuItemElement {
    menu_item()
        .px(scaled(z, 8.0))
        .py(scaled(z, 5.0))
        .bg(theme_color(SURFACE))
        .hover(|s| {
            s.bg(theme_color(INVERSE_BG))
                .text_color(theme_color(INVERSE_FG))
        })
        .focus(|s| {
            s.bg(theme_color(INVERSE_BG))
                .text_color(theme_color(INVERSE_FG))
        })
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
    fn colors(self, selected: bool) -> (ColorRole, ColorRole, ColorRole) {
        if selected {
            (INVERSE_BG, ACCENT, TEXT)
        } else {
            let edge = match self {
                Self::Category => BORDER_DIM,
                Self::Setting | Self::Plain => BORDER_DIM,
            };
            (SURFACE, edge, TEXT_MUTED)
        }
    }
}

pub fn styled_choice(
    style: ChoiceStyle,
    z: &Signal<u8>,
    label: impl IntoReactive<SharedString>,
    selected: impl Fn() -> bool + Clone + 'static,
    on_press: impl Fn() + 'static,
) -> Text {
    let fg = selected.clone();
    let border = selected.clone();
    let fill = selected.clone();
    let underline = selected.clone();
    let label = pix_c(
        label,
        12.0,
        theme_color_with(move || style.colors(fg()).2),
        z,
    );
    button_frame(z, label)
        .bg(theme_color_with(move || style.colors(fill()).0))
        .border_color(theme_color_with(move || style.colors(border()).1))
        .border_b_color(theme_color_with(move || {
            if underline() {
                ACCENT
            } else {
                style.colors(false).1
            }
        }))
        .hover(|s| {
            s.bg(theme_color(INVERSE_BG))
                .border_color(theme_color(ACCENT))
                .text_color(theme_color(INVERSE_FG))
        })
        .focus_visible(focus_ring(z))
        .active(|s| s.translate_x(px(PRESS_SHIFT)).translate_y(px(PRESS_SHIFT)))
        .cursor(Cursor::Pointer)
        .accessibility_state(move || AccessibilityState {
            selected: selected(),
            ..AccessibilityState::default()
        })
        .on_press(on_press)
}

struct ButtonPalette {
    fg: ColorRole,
    border: ColorRole,
    hover_bg: ColorRole,
    hover_border: ColorRole,
    hover_fg: ColorRole,
    active_bg: ColorRole,
    active_border: ColorRole,
    active_fg: ColorRole,
}

fn styled_button(
    zoom: &Signal<u8>,
    label: impl IntoReactive<SharedString>,
    enabled: bool,
    palette: ButtonPalette,
    on_press: impl Fn() + 'static,
) -> Text {
    let z = *zoom;
    let mut button = button_frame(
        &z,
        pix(label, 12.0, if enabled { palette.fg } else { TEXT_DIM }, &z),
    )
    .border_color(theme_color(if enabled { palette.border } else { DIVIDER }));
    if enabled {
        button = button
            .focus_visible(focus_ring(&z))
            .hover(move |s| {
                s.bg(theme_color(palette.hover_bg))
                    .border_color(theme_color(palette.hover_border))
                    .text_color(theme_color(palette.hover_fg))
            })
            .active(move |s| {
                s.bg(theme_color(palette.active_bg))
                    .border_color(theme_color(palette.active_border))
                    .text_color(theme_color(palette.active_fg))
                    .translate_x(px(PRESS_SHIFT))
                    .translate_y(px(PRESS_SHIFT))
            })
            .cursor(Cursor::Pointer)
            .on_press(on_press);
    }
    button
}

pub fn button(
    zoom: &Signal<u8>,
    label: impl IntoReactive<SharedString>,
    enabled: bool,
    on_press: impl Fn() + 'static,
) -> Text {
    styled_button(
        zoom,
        label,
        enabled,
        ButtonPalette {
            fg: TEXT,
            border: BORDER,
            hover_bg: INVERSE_BG,
            hover_border: ACCENT,
            hover_fg: ACCENT,
            active_bg: SURFACE_RAISED,
            active_border: ACCENT,
            active_fg: INVERSE_FG,
        },
        on_press,
    )
}

/// Primary CRT phosphor CTA with deep dark foreground.
pub fn primary_button(
    zoom: &Signal<u8>,
    label: impl IntoReactive<SharedString>,
    enabled: bool,
    on_press: impl Fn() + 'static,
) -> Text {
    let z = *zoom;
    if !enabled {
        return button(zoom, label, false, on_press);
    }
    button_frame(&z, pix(label, 12.0, ON_ACCENT, &z))
        .bg(theme_color(ACCENT_SURFACE))
        .border_color(theme_color(ACCENT))
        .hover(|s| {
            s.bg(theme_color(ACCENT))
                .border_color(theme_color(BORDER))
                .text_color(theme_color(ON_ACCENT))
        })
        .focus_visible(move |s| {
            s.ring(move || px(if z.get() == 3 { 3.0 } else { 2.0 }))
                .ring_color(theme_color(BORDER))
        })
        .active(|s| {
            s.bg(theme_color(ACCENT_PRESS))
                .border_color(theme_color(ACCENT_PRESS))
                .text_color(theme_color(ON_ACCENT))
                .translate_x(px(PRESS_SHIFT))
                .translate_y(px(PRESS_SHIFT))
        })
        .cursor(Cursor::Pointer)
        .on_press(on_press)
}

pub fn danger_button(
    zoom: &Signal<u8>,
    label: impl IntoReactive<SharedString>,
    enabled: bool,
    on_press: impl Fn() + 'static,
) -> Text {
    styled_button(
        zoom,
        label,
        enabled,
        ButtonPalette {
            fg: DANGER,
            border: DANGER,
            hover_bg: DANGER,
            hover_border: DANGER,
            hover_fg: ON_DANGER,
            active_bg: DANGER,
            active_border: DANGER,
            active_fg: ON_DANGER,
        },
        on_press,
    )
}

/// Low-FPS (6 Hz) stepped pixel block loader.
pub fn spinner(zoom: &Signal<u8>) -> View {
    let z = *zoom;
    let mut blocks = view().flex_row().items_center().gap(scaled(&z, 2.0));
    for step in 0..4 {
        blocks = blocks.child(
            view()
                .w(scaled(&z, 4.0))
                .h(scaled(&z, 4.0))
                .bg(theme_color(ACCENT))
                .animation(
                    KeyframeAnimation::new(Keyframes::Pulse)
                        .duration(666.0)
                        .delay(step as f32 * 166.0)
                        .frame_rate(6.0),
                ),
        );
    }
    blocks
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
    fn choice_styles_invert_when_selected_in_both_themes() {
        let runtime = nsh_core::element::reactive::Runtime::default();
        let _entered = runtime.enter();
        for theme in Theme::BUILT_INS {
            apply_theme(theme.palette(None));
            assert!(ChoiceStyle::Setting.colors(true) == (INVERSE_BG, ACCENT, TEXT));
            assert!(ChoiceStyle::Setting.colors(false) == (SURFACE, BORDER_DIM, TEXT_MUTED));
            assert!(ChoiceStyle::Category.colors(true) == (INVERSE_BG, ACCENT, TEXT));
        }
    }

    #[test]
    fn bundled_woff2_fonts_keep_family_names_and_decompress_at_runtime() {
        assert_eq!(PIXEL_FONT.family, "Fusion Pixel 12px Prop zh-Hans");
        assert_eq!(LATIN_BODY_FONT.family, "Cuprum Terminus");
        assert_eq!(LATIN_DISPLAY_FONT.family, "Cuprum Display");
        let bundle = nsh_core::prelude::assets!();
        for asset in [PIXEL_FONT, LATIN_BODY_FONT, LATIN_DISPLAY_FONT] {
            let entry = bundle
                .iter()
                .find(|file| file.uri == asset.uri)
                .unwrap_or_else(|| panic!("missing bundled font {}", asset.uri));
            assert_eq!(entry.kind, nsh_core::element::AssetKind::Font);
            let path = entry
                .source
                .unwrap_or_else(|| panic!("missing source path for {}", asset.uri));
            let bytes =
                std::fs::read(path).unwrap_or_else(|e| panic!("failed to read {path}: {e}"));
            assert_eq!(&bytes[..4], b"wOF2", "expected WOFF2 for {}", asset.uri);
            let decoded = nsh_core::font_data(&bytes)
                .unwrap_or_else(|e| panic!("failed to decode {}: {e}", asset.uri));
            assert!(
                decoded.starts_with(b"\x00\x01\x00\x00") || decoded.starts_with(b"OTTO"),
                "unexpected SFNT header for {}",
                asset.uri
            );
        }
    }
}
