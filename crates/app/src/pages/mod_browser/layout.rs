//! Shared results/detail layout and keyboard focus handoff.

use crate::components::{button, focus_ring, scaled};
use crate::palette::*;
use crate::shell::keyboard::{FocusList, captures};
use nsh_core::prelude::*;

pub(in crate::pages) const CARD_GAP: f32 = 8.0;

pub(in crate::pages) fn info_columns(width: f32, zoom: u8) -> u16 {
    (((width / f32::from(zoom) + CARD_GAP) / (276.0 + CARD_GAP)) as u16).clamp(1, 5)
}

#[derive(Clone, Copy)]
pub(in crate::pages) struct DetailSelection {
    pub id: Signal<Option<String>>,
    visible: Signal<bool>,
    pub focus: FocusList,
    columns: Stored<u16>,
    back_button: ElementRef,
    returning: Signal<bool>,
}

impl DetailSelection {
    pub fn new() -> Self {
        Self {
            id: signal(None),
            visible: signal(false),
            focus: FocusList::new(),
            columns: stored(1),
            back_button: element_ref(),
            returning: signal(false),
        }
    }

    pub fn set_columns(self, count: u16) {
        self.columns.with(|columns| *columns = count);
    }

    pub fn open(self, id: String) {
        self.returning.set(false);
        self.id.set(Some(id));
        self.visible.set(true);
        self.back_button.focus();
    }

    pub fn current(self) -> Option<String> {
        self.visible.get().then(|| self.id.get()).flatten()
    }

    pub fn clear(self) {
        self.visible.set(false);
        self.id.set(None);
        self.returning.set(false);
    }

    pub(in crate::pages) fn back(self) {
        self.visible.set(false);
        self.returning.set(true);
    }

    fn restore_focus(self) {
        if self.returning.get() {
            after_answer(move || {
                if !self.returning.get_untracked() {
                    return;
                }
                self.returning.set(false);
                if let Some(id) = self.id.get_untracked().filter(|id| self.focus.contains(id)) {
                    self.focus.focus(&id);
                } else {
                    self.focus.fallback.focus();
                }
            });
        }
    }

    pub fn row(self, row: View, id: String) -> View {
        let anchor = self.focus.register(&id);
        let target = id.clone();
        let activate = id.clone();
        row.element_ref(&anchor)
            .focusable(true)
            .on_layout(move |_: &Bounds<Points>| {
                if self.visible.get_untracked() && self.id.get_untracked().as_ref() == Some(&target)
                {
                    self.focus.reveal(anchor);
                }
            })
            .on_press(move || self.open(activate.clone()))
            .capture_keys(captures(&[
                "left", "right", "up", "down", "home", "end", "escape",
            ]))
            .on_key_down(move |event: &KeyEvent| {
                if !event.default_prevented {
                    return;
                }
                let stride = self.columns.with(|columns| *columns) as isize;
                match event.key.as_str() {
                    "ArrowLeft" => self.focus.step(&id, -1),
                    "ArrowRight" => self.focus.step(&id, 1),
                    "ArrowUp" => self.focus.step(&id, -stride),
                    "ArrowDown" => self.focus.step(&id, stride),
                    "Home" => self.focus.edge(false),
                    "End" => self.focus.edge(true),
                    "Escape" if self.visible.get_untracked() => self.back(),
                    _ => {}
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[component]
    fn Probe() -> impl IntoElement {
        let selection = DetailSelection::new();
        selection.open("package".into());
        assert_eq!(selection.current().as_deref(), Some("package"));
        selection.back();
        assert!(selection.current().is_none());
        assert_eq!(selection.id.get().as_deref(), Some("package"));
        selection.clear();
        assert!(selection.id.get().is_none());
        ran();
        view()
    }

    thread_local! { static RAN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

    fn ran() {
        RAN.set(true);
    }

    #[test]
    fn back_retains_identity_until_results_change() {
        let mut core = nsh_core::Core::new(nsh_core::ApproxTextEngine, size(px(320.0), px(480.0)));
        core.mount_root(&nsh_core::element::Root::of::<Probe>());
        core.commit();
        assert!(RAN.get(), "browser probe did not finish");
    }
}

pub(in crate::pages) fn split_view(
    z: Signal<u8>,
    wide: Memo<bool>,
    selection: DetailSelection,
    has_detail: impl Fn() -> bool + Clone + 'static,
    list: impl Fn() -> View + 'static,
    detail: impl Fn() -> View + 'static,
) -> View {
    let list_detail = has_detail.clone();
    let present = has_detail.clone();
    effect(move || {
        if selection.current().is_some() && !present() {
            selection.back();
        }
    });
    effect(move || selection.restore_focus());
    view()
        .flex_row()
        .flex_1()
        .min_h(px(0.0))
        .min_w(px(0.0))
        .gap(scaled(&z, 8.0))
        .child(when(
            move || wide.get() || !list_detail(),
            move || {
                list()
                    .flex_grow(35.0)
                    .focusable(true)
                    .focus_visible(focus_ring(&z))
                    .label(move || t!("browser.results"))
                    .element_ref(&selection.focus.fallback)
            },
        ))
        .child(when(has_detail, move || {
            let back = selection.back_button;
            let first = std::cell::Cell::new(true);
            view()
                .flex_col()
                .flex_1()
                .flex_grow(65.0)
                .min_w(px(0.0))
                .min_h(px(0.0))
                .bg(theme_color(SURFACE))
                .border(scaled(&z, 1.0))
                .border_color(theme_color(BORDER_DIM))
                .on_key_down(move |event: &KeyEvent| {
                    if !event.default_prevented && event.key.as_str().eq_ignore_ascii_case("escape")
                    {
                        selection.back();
                    }
                })
                .child(
                    view().flex_row().p(scaled(&z, 6.0)).child(
                        button(
                            &z,
                            move || t!("browser.back"),
                            true,
                            move || {
                                selection.back();
                            },
                        )
                        .element_ref(&back)
                        .on_layout(move |_: &Bounds<Points>| {
                            if first.replace(false) {
                                back.focus();
                            }
                        }),
                    ),
                )
                .child(detail())
        }))
}

pub(in crate::pages) fn split_catalogue<T: Clone + PartialEq + 'static>(
    zoom: Signal<u8>,
    wide: Memo<bool>,
    selection: DetailSelection,
    selected: Memo<Option<T>>,
    key: impl Fn(&T) -> String + Clone + 'static,
    list: impl Fn() -> View + 'static,
    render_detail: impl Fn(ReadSignal<T>) -> View + Clone + 'static,
) -> View {
    split_view(
        zoom,
        wide,
        selection,
        move || selected.with(Option::is_some),
        list,
        move || {
            let key = key.clone();
            let render_detail = render_detail.clone();
            view().flex_col().flex_1().min_h(px(0.0)).child(each(
                move || selected.get().into_iter().collect::<Vec<_>>(),
                move |row| key(row),
                move |row, _| render_detail(row),
            ))
        },
    )
}

pub(in crate::pages) fn reading_pane(compact: bool, header: View, body: View) -> View {
    let pane = view().flex_col().flex_1().min_w(px(0.0)).min_h(px(0.0));
    let reading = scroll().flex_1().min_h(px(0.0)).scrollbar(true);
    if compact {
        pane.child(reading.child(view().flex_col().min_w(px(0.0)).child(header).child(body)))
    } else {
        pane.child(header).child(reading.child(body))
    }
}
