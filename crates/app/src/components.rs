//! Shared pixel controls, typography, shaders and scrollbars.
mod clipboard;
mod fx;
mod markdown;
pub(crate) mod shaders;
pub(crate) use markdown::markdown;
mod widgets;

pub(crate) fn install_scrollbars(zoom: nsh_core::prelude::Signal<u8>) {
    use crate::palette::{BORDER, theme_color};
    use nsh_core::prelude::*;
    let tint = theme_color(BORDER);
    effect(move || {
        let mut look = nsh_base::ScrollbarLook::default();
        let width = u16::from(zoom.get()) * 5 + 3;
        look.class = Some(format!("absolute top-0 right-0 bottom-0 w-[{width}px] p-[2px]").into());
        look.thumb_class = Some("w-full".into());
        look.thumb_style = nsh_core::element::StyleRefinement::default()
            .bg(tint())
            .into();
        let mut theme = nsh_base::ScrollbarTheme::default();
        theme.mode = nsh_base::ScrollbarMode::Hover;
        theme.vertical = Some(look);
        nsh_base::set_scrollbar_theme(Some(theme));
    });
}

pub(crate) use clipboard::copy_button;
pub(crate) use fx::PRESS_SHIFT;
pub(crate) use widgets::{
    ChoiceStyle, action_menu, action_menu_item, body_font_family, border_w, button, check_cell,
    choice_button, confirmation_dialog, danger_button, focus_ring, meter, panel, pix, pix_c,
    pix_display, pixel_icon, pixel_icon_16, primary_button, scaled, spinner, styled_choice,
    text_input, wrap_row,
};
