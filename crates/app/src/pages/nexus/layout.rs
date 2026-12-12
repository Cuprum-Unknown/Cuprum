//! Shared results/detail layout and keyboard focus handoff.

use crate::components::{button, focus_ring, rise_in, scaled};
use crate::palette::*;
use nsh_core::prelude::*;

#[derive(Clone, Copy)]
pub(super) struct DetailSelection {
    pub id: Signal<Option<String>>,
    visible: Signal<bool>,
    return_to: Signal<Option<String>>,
    trigger: Signal<Option<ElementRef>>,
    list_fallback: ElementRef,
    return_to_list: Signal<bool>,
    focus_detail: Signal<bool>,
}

impl DetailSelection {
    pub fn new() -> Self {
        Self {
            id: signal(None),
            visible: signal(false),
            return_to: signal(None),
            trigger: signal(None),
            list_fallback: element_ref(),
            return_to_list: signal(false),
            focus_detail: signal(false),
        }
    }

    pub fn open(self, id: String, trigger: ElementRef) {
        self.return_to.set(None);
        self.return_to_list.set(false);
        self.trigger.set(Some(trigger));
        self.focus_detail.set(true);
        self.id.set(Some(id));
        self.visible.set(true);
    }

    pub fn current(self) -> Option<String> {
        self.visible.get().then(|| self.id.get()).flatten()
    }

    pub fn clear(self) {
        self.visible.set(false);
        self.return_to.set(None);
        self.return_to_list.set(false);
        self.trigger.set(None);
        self.focus_detail.set(false);
        self.id.set(None);
    }

    pub(super) fn back(self, wide: bool, in_results: bool) {
        self.return_to.set(if !wide && in_results {
            self.id.get_untracked()
        } else {
            None
        });
        self.return_to_list.set(!wide && !in_results);
        self.visible.set(false);
        self.focus_detail.set(false);
        if wide {
            let trigger = self.trigger.get_untracked().filter(|_| in_results);
            trigger.unwrap_or(self.list_fallback).focus();
        }
    }

    pub fn restore_row(self, id: &str, trigger: ElementRef) {
        if self.id.get_untracked().as_deref() == Some(id) {
            self.trigger.set(Some(trigger));
        }
        if self.return_to.get_untracked().as_deref() == Some(id) {
            self.return_to.set(None);
            trigger.focus();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[component]
    fn Probe() -> impl IntoElement {
        let selection = DetailSelection::new();
        let trigger = element_ref();
        selection.open("package".into(), trigger);
        assert_eq!(selection.current().as_deref(), Some("package"));
        selection.back(false, true);
        assert!(selection.current().is_none());
        assert_eq!(selection.return_to.get().as_deref(), Some("package"));
        assert!(!selection.return_to_list.get());
        selection.open("removed".into(), trigger);
        selection.back(false, false);
        assert!(selection.return_to.get().is_none());
        assert!(selection.return_to_list.get());
        ran();
        view()
    }

    thread_local! { static RAN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

    fn ran() {
        RAN.set(true);
    }

    #[test]
    fn narrow_back_targets_the_original_row_or_results() {
        let mut core = nsh_core::Core::new(nsh_core::ApproxTextEngine, size(px(320.0), px(480.0)));
        core.mount_root(&nsh_core::element::Root::of::<Probe>());
        core.commit();
        assert!(RAN.get(), "browser probe did not finish");
    }
}

pub(super) fn split_view(
    z: Signal<u8>,
    wide: Memo<bool>,
    selection: DetailSelection,
    in_results: Memo<bool>,
    has_detail: impl Fn() -> bool + Clone + 'static,
    list: impl Fn() -> View + 'static,
    detail: impl Fn() -> View + 'static,
) -> View {
    let list_detail = has_detail.clone();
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
                    .focusable(true)
                    .focus_visible(focus_ring(&z))
                    .label(move || t!("browser.results"))
                    .element_ref(&selection.list_fallback)
                    .on_layout(move |_: &Bounds<Points>| {
                        if selection.return_to_list.get_untracked() {
                            selection.return_to_list.set(false);
                            selection.list_fallback.focus();
                        }
                    })
            },
        ))
        .child(when(has_detail, move || {
            let back = element_ref();
            let can_focus = selection.focus_detail;
            view()
                .flex_col()
                .flex_1()
                .min_w(px(0.0))
                .min_h(px(0.0))
                .bg(theme_color(SURFACE))
                .border(scaled(&z, 1.0))
                .border_color(theme_color(BORDER_DIM))
                .bind_motion(&rise_in())
                .on_key_down(move |event: &KeyEvent| {
                    if !event.default_prevented && event.key.as_str().eq_ignore_ascii_case("escape")
                    {
                        selection.back(wide.get_untracked(), in_results.get_untracked());
                    }
                })
                .child(
                    view().p(scaled(&z, 8.0)).child(
                        button(
                            &z,
                            move || t!("browser.back"),
                            true,
                            move || {
                                selection.back(wide.get_untracked(), in_results.get_untracked());
                            },
                        )
                        .element_ref(&back)
                        .on_layout(move |_: &Bounds<Points>| {
                            if can_focus.get_untracked() {
                                can_focus.set(false);
                                back.focus();
                            }
                        }),
                    ),
                )
                .child(detail())
        }))
}
