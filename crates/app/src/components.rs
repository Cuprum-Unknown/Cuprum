//! Shared pixel controls, typography and motion.
mod clipboard;
mod fx;
mod markdown;
pub(crate) use markdown::markdown;
mod widgets;

pub(crate) use clipboard::copy_button;
pub(crate) use fx::{PRESS_SHIFT, STATE_MS, states};
pub(crate) use widgets::{
    ChoiceStyle, PIXEL_FONT, action_menu, action_menu_item, button, check_cell, choice_button,
    confirmation_dialog, danger_button, fade_in, focus_ring, meter, panel, pix, pix_c, pixel_icon,
    primary_button, rise_in, scaled, spinner, styled_choice, text_input,
};
