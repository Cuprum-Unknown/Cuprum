//! Hub home: game entry point, reorderable details and cached announcements.

use super::settings::game_folder_path;
use crate::app_state::Ui;
use crate::components::{button, fade_in, pix, pix_c, pixel_icon, rise_in, scaled, wrap_row};
use crate::palette::*;
use crate::shell::nav;
use cuprum_core::install::Status as BepInExStatus;
use nsh_base::tooltip;
use nsh_core::EllipsizeMode;
use nsh_core::element::{AnimatedValue, Animation};
use nsh_core::prelude::*;

const TILE_IDS: [&str; 4] = ["game", "mods", "catalogue", "ready"];
const TWO_COLUMN_WIDTH: f32 = 352.0;
const GRIP: [u8; 8] = [0x00, 0x24, 0x24, 0x00, 0x24, 0x24, 0x00, 0x00];

#[derive(Clone, Copy)]
struct HomeDrag {
    order: Signal<Vec<String>>,
    dragging: Signal<Option<usize>>,
    settling: Signal<bool>,
    slots: Signal<[Option<Bounds<Points>>; TILE_IDS.len()]>,
    offsets: [[AnimatedValue; 2]; TILE_IDS.len()],
}

struct CardParts {
    tag: &'static str,
    value: AnyElement,
    page: &'static str,
    action: &'static str,
}

pub fn hub_home(ui: &Ui) -> impl IntoElement {
    let z = ui.zoom;
    let order = signal(normalized_order(&ui.settings.get().home_order));
    let width = signal(0.0_f32);
    let columns = computed(move || {
        if width.get() >= scaled(&z, TWO_COLUMN_WIDTH)().0 {
            2
        } else {
            1
        }
    });
    let drag = HomeDrag {
        order,
        dragging: signal(None::<usize>),
        settling: signal(false),
        slots: signal([None; TILE_IDS.len()]),
        offsets: std::array::from_fn(|_| [animated_value(0.0), animated_value(0.0)]),
    };
    let announcement = ui.announcement;
    let tiles = ui.clone();
    view()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .bind_motion(&rise_in())
        .gap(scaled(&z, 12.0))
        .child(pix(move || nav::title(nav::HOME), 18.0, TEXT, &z))
        .child(game_panel(ui))
        .child(
            view()
                .grid()
                .w_full()
                .grid_cols(move || columns.get())
                .grid_rows(move || TILE_IDS.len() as u16 / columns.get())
                .gap(scaled(&z, 8.0))
                .on_layout(move |bounds: &Bounds<Points>| width.set(bounds.size.width.0))
                .child(each(
                    order,
                    |id| id.clone(),
                    move |id, index| {
                        let id = id.get_untracked();
                        let parts = card_parts(&tiles, &id);
                        tile(&tiles, drag, index, tile_index(&id), parts)
                    },
                )),
        )
        .child(when(
            move || {
                announcement
                    .get()
                    .is_some_and(|text| !text.trim().is_empty())
            },
            move || announcement_panel(z, announcement),
        ))
}

fn game_panel(ui: &Ui) -> View {
    let z = ui.zoom;
    let settings = ui.settings;
    let bridge = ui.bridge;
    let launch = ui.clone();
    let configure = ui.clone();
    let multiplayer = ui.clone();
    let configured = move || !settings.get().game_path.trim().is_empty();
    let running = move || bridge.get().game_running;
    game_panel_view(
        z,
        configured,
        running,
        move || launch.launch_game(),
        move || configure.page.set(nav::SETTINGS),
        move || multiplayer.page.set(nav::MULTIPLAYER),
    )
}

fn game_panel_view(
    z: Signal<u8>,
    configured: impl Fn() -> bool + Copy + 'static,
    running: impl Fn() -> bool + Copy + 'static,
    on_launch: impl Fn() + Clone + 'static,
    on_configure: impl Fn() + Clone + 'static,
    on_multiplayer: impl Fn() + 'static,
) -> View {
    wrap_row(&z, 12.0)
        .justify_between()
        .p(scaled(&z, 16.0))
        .bg(theme_color(SURFACE_RAISED))
        .border(scaled(&z, 1.0))
        .border_color(theme_color(BORDER_DIM))
        .border_t(scaled(&z, 2.0))
        .border_t_color(theme_color(ACCENT))
        .child(
            view()
                .flex_col()
                .min_w(px(0.0))
                .max_w(percentage(1.0))
                .gap(scaled(&z, 6.0))
                .child(pix(move || t!("app.game"), 20.0, TEXT, &z))
                .child(pix_c(
                    move || {
                        if running() {
                            t!("home.game_running")
                        } else if configured() {
                            t!("home.game_configured")
                        } else {
                            t!("notice.no_game_folder")
                        }
                    },
                    11.0,
                    theme_color_with(move || {
                        if running() {
                            ACCENT
                        } else if configured() {
                            TEXT_MUTED
                        } else {
                            WARN
                        }
                    }),
                    &z,
                )),
        )
        .child(
            wrap_row(&z, 8.0)
                .child(when(
                    move || configured() && !running(),
                    move || {
                        let on_launch = on_launch.clone();
                        button(&z, move || t!("topbar.launch"), true, on_launch)
                            .bg(theme_color(ACCENT_SURFACE))
                            .border_color(theme_color(ACCENT))
                    },
                ))
                .child(when(
                    move || !configured() && !running(),
                    move || {
                        let on_configure = on_configure.clone();
                        button(&z, move || t!("home.configure_game"), true, on_configure)
                            .bg(theme_color(ACCENT_SURFACE))
                            .border_color(theme_color(ACCENT))
                    },
                ))
                .child(button(
                    &z,
                    move || t!("nav.multiplayer"),
                    true,
                    on_multiplayer,
                )),
        )
}

fn tile(
    ui: &Ui,
    drag: HomeDrag,
    index: ReadSignal<usize>,
    tile_id: usize,
    parts: CardParts,
) -> View {
    let z = ui.zoom;
    let [offset_x, offset_y] = drag.offsets[tile_id];
    let save_ui = ui.clone();
    let HomeDrag { dragging, .. } = drag;
    let CardParts {
        tag,
        value,
        page,
        action,
    } = parts;
    let body = view()
        .flex_col()
        .flex_1()
        .min_w(px(0.0))
        .gap(scaled(&z, 8.0))
        .child(
            view()
                .flex_row()
                .items_center()
                .justify_between()
                .gap(scaled(&z, 6.0))
                .child(
                    pix(move || t!(tag), 11.0, TEXT_MUTED, &z)
                        .flex_1()
                        .min_w(px(0.0)),
                )
                .child(
                    pixel_icon(GRIP, theme_color(TEXT_DIM), &z)
                        .cursor(Cursor::Grab)
                        .tooltip(tooltip().child(pix(
                            move || t!("home.order_hint"),
                            11.0,
                            TEXT,
                            &z,
                        ))),
                ),
        )
        .child(
            view()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(scaled(&z, 6.0))
                .child(view().flex_1().min_w(px(0.0)).child(value))
                .child(page_button(ui, page, action)),
        );
    view()
        .flex_col()
        .min_w(px(0.0))
        .min_h(scaled(&z, 64.0))
        .p(scaled(&z, 12.0))
        .bg(theme_color_with(move || {
            if dragging.get() == Some(index.get()) {
                SURFACE_RAISED
            } else {
                SURFACE
            }
        }))
        .border(scaled(&z, 1.0))
        .border_color(theme_color_with(move || {
            if dragging.get() == Some(index.get()) {
                ACCENT
            } else {
                BORDER_DIM
            }
        }))
        .hover(|s| {
            s.bg(theme_color(SURFACE_RAISED))
                .border_color(theme_color(ACCENT))
        })
        .z_index(move || {
            if dragging.get() == Some(index.get()) {
                10
            } else {
                0
            }
        })
        .on_layout(move |bounds: &Bounds<Points>| {
            drag.slots.update(|slots| slots[tile_id] = Some(*bounds));
        })
        .pan_enabled(move || !drag.settling.get())
        .bind_translate_x(&offset_x)
        .bind_translate_y(&offset_y)
        .pan_values(Some(&offset_x), Some(&offset_y))
        .on_pan_start(move |_event: &PanEvent| {
            dragging.set(Some(index.get_untracked()));
        })
        .on_pan_end(move |event: &PanEvent| {
            finish_drag(&save_ui, drag, index.get_untracked(), event);
        })
        .bind_motion(&fade_in())
        .child(body)
}

fn finish_drag(ui: &Ui, drag: HomeDrag, from: usize, event: &PanEvent) {
    let current = drag.order.get_untracked();
    let measured = drag.slots.get_untracked();
    let slots: Vec<_> = current.iter().map(|id| measured[tile_index(id)]).collect();
    let target = if event.cancelled {
        from
    } else {
        reorder_target(&slots, from, [event.translation.x.0, event.translation.y.0])
    };
    let next = moved(&current, from, target);
    let spring = Spring {
        stiffness: 360.0,
        damping: 38.0,
        velocity: Some(0.0),
        ..Spring::default()
    };
    let mut animations = Vec::new();
    for (old, id) in current.iter().enumerate() {
        let Some(new) = next.iter().position(|candidate| candidate == id) else {
            continue;
        };
        if old == new && old != from {
            continue;
        }
        let [dx, dy] = match (slots[old], slots[new]) {
            (Some(start), Some(end)) => [
                end.origin.x.0 - start.origin.x.0,
                end.origin.y.0 - start.origin.y.0,
            ],
            _ => [0.0, 0.0],
        };
        let [x, y] = drag.offsets[tile_index(id)];
        animations.extend([
            Animation::spring(&x, dx, spring),
            Animation::spring(&y, dy, spring),
        ]);
    }
    drag.settling.set(true);
    let end = Animation::parallel(animations).start();
    let ui = ui.clone();
    spawn(async move {
        let finished = end.await;
        for [x, y] in drag.offsets {
            x.set(0.0);
            y.set(0.0);
        }
        drag.dragging.set(None);
        drag.settling.set(false);
        if finished && target != from {
            drag.order.set(next.clone());
            ui.save_home_order(next);
        }
    });
}

fn tile_index(id: &str) -> usize {
    TILE_IDS
        .iter()
        .position(|&tile| tile == id)
        .unwrap_or_default()
}

fn reorder_target(slots: &[Option<Bounds<Points>>], from: usize, offset: [f32; 2]) -> usize {
    let Some(Some(start)) = slots.get(from) else {
        return from;
    };
    let center = |bounds: &Bounds<Points>| {
        [
            bounds.origin.x.0 + bounds.size.width.0 / 2.0,
            bounds.origin.y.0 + bounds.size.height.0 / 2.0,
        ]
    };
    let [x, y] = center(start);
    let [dx, dy] = offset;
    slots
        .iter()
        .enumerate()
        .filter_map(|(index, slot)| {
            let [cx, cy] = center(slot.as_ref()?);
            let distance = (cx - x - dx).powi(2) + (cy - y - dy).powi(2);
            Some((index, distance))
        })
        .min_by(|a, b| {
            a.1.total_cmp(&b.1)
                .then_with(|| (b.0 == from).cmp(&(a.0 == from)))
        })
        .map_or(from, |(index, _)| index)
}

fn normalized_order(order: &[String]) -> Vec<String> {
    let mut normalized: Vec<String> = Vec::with_capacity(TILE_IDS.len());
    for id in order {
        if TILE_IDS.contains(&id.as_str()) && !normalized.contains(id) {
            normalized.push(id.clone());
        }
    }
    for id in TILE_IDS {
        if !normalized.iter().any(|saved| saved.as_str() == id) {
            normalized.push(id.to_owned());
        }
    }
    normalized
}

fn moved(order: &[String], from: usize, to: usize) -> Vec<String> {
    if from == to || from >= order.len() || to >= order.len() {
        return order.to_vec();
    }
    let mut next = order.to_vec();
    let id = next.remove(from);
    next.insert(to, id);
    next
}

fn announcement_panel(z: Signal<u8>, announcement: Signal<Option<String>>) -> View {
    view()
        .flex_col()
        .gap(scaled(&z, 6.0))
        .p(scaled(&z, 12.0))
        .border_t(scaled(&z, 1.0))
        .border_t_color(theme_color(BORDER_DIM))
        .bind_motion(&fade_in())
        .child(pix(
            move || t!("home.announcement.tag"),
            11.0,
            TEXT_MUTED,
            &z,
        ))
        .child(pix(
            move || announcement.get().unwrap_or_default(),
            12.0,
            TEXT,
            &z,
        ))
}

fn page_button(ui: &Ui, target: &'static str, label: &'static str) -> Text {
    let page = ui.page;
    button(&ui.zoom, move || t!(label), true, move || page.set(target))
}

fn card_parts(ui: &Ui, id: &str) -> CardParts {
    let z = ui.zoom;
    match id {
        "game" => {
            let ui = ui.clone();
            let path = move || game_folder_path(&ui).unwrap_or_else(|| t!("common.not_set"));
            CardParts {
                tag: "settings.game_folder",
                value: pix(path.clone(), 12.0, TEXT, &z)
                    .number_of_lines(1)
                    .text_overflow(EllipsizeMode::Middle)
                    .tooltip(tooltip().child(pix(path, 11.0, TEXT, &z)))
                    .into_element(),
                page: nav::SETTINGS,
                action: "home.game_settings",
            }
        }
        "mods" => {
            let mods = ui.mods;
            CardParts {
                tag: "nav.local_mods",
                value: pix(move || mods.get().len().to_string(), 20.0, TEXT, &z).into_element(),
                page: nav::LOCAL,
                action: "home.manage_mods",
            }
        }
        "catalogue" => {
            let rows = ui.remote_all;
            CardParts {
                tag: "nav.mod_browser",
                value: pix(
                    move || {
                        rows.with(|rows| {
                            rows.iter()
                                .filter(|row| row.thunderstore.is_some() || row.nexus.is_some())
                                .count()
                        })
                        .to_string()
                    },
                    20.0,
                    TEXT,
                    &z,
                )
                .into_element(),
                page: nav::BROWSE,
                action: "home.browse_catalogue",
            }
        }
        _ => {
            let status = ui.bepinex;
            CardParts {
                tag: "home.ready.tag",
                value: pix_c(
                    move || ready_text(status.get()),
                    14.0,
                    theme_color_with(move || ready_color(status.get())),
                    &z,
                )
                .into_element(),
                page: nav::SETTINGS,
                action: "home.component_settings",
            }
        }
    }
}

fn ready_text(status: Option<BepInExStatus>) -> String {
    match status {
        Some(status) if status.complete => t!("home.ready.done"),
        Some(_) => t!("home.ready.incomplete"),
        None => t!("home.ready.unknown"),
    }
}

fn ready_color(status: Option<BepInExStatus>) -> ColorRole {
    match status {
        Some(status) if status.complete => ACCENT,
        Some(_) => WARN,
        None => TEXT_DIM,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slot(x: f32, y: f32) -> Option<Bounds<Points>> {
        Some(Bounds::new(
            Point::new(px(x), px(y)),
            Size::new(px(120.0), px(70.0)),
        ))
    }

    #[component]
    fn NarrowGamePanelProbe() -> impl IntoElement {
        let z = signal(2u8);
        view().flex_col().size_full().child(game_panel_view(
            z,
            || true,
            || false,
            || {},
            || {},
            || {},
        ))
    }

    #[test]
    fn game_panel_keeps_title_and_actions_inside_narrow_card() {
        use nsh_core::{MountItem, NodeId};
        use std::collections::HashMap;

        let mut core = nsh_core::Core::new(nsh_core::ApproxTextEngine, size(px(231.0), px(600.0)));
        core.set_environment(Default::default());
        core.mount_root(&nsh_core::element::Root::of::<NarrowGamePanelProbe>());
        let batch = core.commit().expect("game panel layout batch");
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
                _ => {}
            }
        }
        assert!(!frames.is_empty());
        for (&child, &parent) in &parents {
            let (Some(child_frame), Some(parent_frame)) = (frames.get(&child), frames.get(&parent))
            else {
                continue;
            };
            let right = child_frame.origin.x.0 + child_frame.size.width.0;
            assert!(
                right <= parent_frame.size.width.0 + 0.5,
                "game_panel child {child:?} (x={}, w={}) overflowed parent {parent:?} width {}",
                child_frame.origin.x.0,
                child_frame.size.width.0,
                parent_frame.size.width.0,
            );
        }
    }

    #[test]
    fn selects_the_nearest_slot_by_actual_card_positions() {
        let grid = [
            slot(0.0, 0.0),
            slot(130.0, 0.0),
            slot(0.0, 80.0),
            slot(130.0, 80.0),
        ];
        assert_eq!(reorder_target(&grid, 0, [30.0, 15.0]), 0);
        assert_eq!(reorder_target(&grid, 0, [65.0, 0.0]), 0);
        assert_eq!(reorder_target(&grid, 1, [150.0, 0.0]), 1);
        assert_eq!(reorder_target(&grid, 0, [120.0, 80.0]), 3);
        let column = [
            slot(0.0, 0.0),
            slot(0.0, 80.0),
            slot(0.0, 160.0),
            slot(0.0, 240.0),
        ];
        assert_eq!(reorder_target(&column, 0, [150.0, 0.0]), 0);
        assert_eq!(reorder_target(&column, 0, [0.0, 218.0]), 3);
    }
}
