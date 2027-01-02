//! Selection is scoped to visible deployment paths.
use super::*;
use crate::components::{check_cell, danger_button};
use nsh_core::Checked;
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
pub(super) struct Selection {
    pub keys: Signal<BTreeSet<String>>,
    order: Memo<Vec<String>>,
    anchor: Signal<Option<String>>,
}

fn change(
    keys: &mut BTreeSet<String>,
    order: &[String],
    anchor: Option<&str>,
    key: &str,
    range: bool,
) {
    let Some(end) = order.iter().position(|k| k == key) else {
        return;
    };
    let start = anchor
        .filter(|_| range)
        .and_then(|a| order.iter().position(|k| k == a))
        .unwrap_or(end);
    let add = !keys.contains(key);
    for target in &order[start.min(end)..=start.max(end)] {
        if add {
            keys.insert(target.clone());
        } else {
            keys.remove(target);
        }
    }
}

impl Selection {
    pub fn new(ui: &Ui, visible: Memo<Vec<LocalModRow>>) -> Self {
        let keys = ui.batch_selection;
        let order = computed(move || {
            visible.with(|rows| {
                rows.iter()
                    .filter(|r| r.selectable())
                    .map(LocalModRow::focus_key)
                    .collect::<Vec<_>>()
            })
        });
        let anchor = signal(None::<String>);
        let this = Self {
            keys,
            order,
            anchor,
        };
        let keyboard = Keyboard::get();
        let detail = ui.local_detail;
        effect(move || {
            let list = order.get();
            let valid: BTreeSet<_> = list.iter().cloned().collect();
            let current = keys.get_untracked();
            let retained = crate::app_state::prune_selection(&current, &valid);
            if current != retained {
                keys.set(retained);
            }
            if anchor
                .get_untracked()
                .is_some_and(|key| !valid.contains(&key))
            {
                anchor.set(None);
            }
            let list =
                visible.with(|rows| rows.iter().map(LocalModRow::focus_key).collect::<Vec<_>>());
            if detail
                .get_untracked()
                .is_some_and(|key| !list.contains(&key))
            {
                detail.set(None);
            }
            keyboard.local.set_order(list, keyboard.active(Area::Local));
        });
        keyboard.local_shortcuts(move || this.all(), move || this.clear());
        this
    }
    fn all(self) {
        self.keys
            .set(self.order.get_untracked().into_iter().collect());
        self.anchor.set(None);
    }
    fn clear(self) {
        self.keys.set(BTreeSet::new());
        self.anchor.set(None);
    }
    fn invert(self) {
        let old = self.keys.get_untracked();
        self.keys.set(
            self.order
                .get_untracked()
                .into_iter()
                .filter(|k| !old.contains(k))
                .collect(),
        );
        self.anchor.set(None);
    }
    pub fn toggle(self, key: &str, range: bool) {
        let anchor = self.anchor.get_untracked();
        if !self
            .order
            .with_untracked(|order| order.iter().any(|k| k == key))
        {
            return;
        }
        self.order.with_untracked(|order| {
            self.keys
                .update(|keys| change(keys, order, anchor.as_deref(), key, range))
        });
        if !range || anchor.is_none() {
            self.anchor.set(Some(key.to_owned()));
        }
    }

    pub fn checkbox(self, z: &Signal<u8>, row: &LocalModRow) -> View {
        if !row.selectable() {
            return view().w(scaled(z, 22.)).flex_shrink_0();
        }
        let key = row.focus_key();
        let watched = key.clone();
        let name = row.item.name.clone();
        let checked = computed(move || self.keys.with(|keys| keys.contains(&watched)));
        check_cell(
            z,
            move || t!("local.select_one", name = name.clone()),
            move || {
                if checked.get() {
                    Checked::True
                } else {
                    Checked::False
                }
            },
            move |range| self.toggle(&key, range),
        )
    }

    pub fn select_all_checkbox(self, z: &Signal<u8>) -> impl IntoElement + use<> {
        let z = *z;
        let total = move || self.order.with(Vec::len);
        let count = move || self.keys.with(BTreeSet::len);
        when(
            move || total() > 0,
            move || {
                check_cell(
                    &z,
                    move || t!("local.select_visible"),
                    move || match count() {
                        0 => Checked::False,
                        n if n == total() => Checked::True,
                        _ => Checked::Mixed,
                    },
                    move |_| {
                        if count() == total() {
                            self.clear()
                        } else {
                            self.all()
                        }
                    },
                )
            },
        )
    }

    pub fn toolbar(self, ui: &Ui, visible: Memo<Vec<LocalModRow>>) -> impl IntoElement + use<> {
        let z = ui.zoom;
        let owner = ui.clone();
        let keys = Keyboard::get();
        let total = move || self.order.with(Vec::len);
        let count = move || self.keys.with(BTreeSet::len);
        when(
            move || count() > 0,
            move || {
                let owner = owner.clone();
                view()
                    .flex_row()
                    .items_center()
                    .flex_wrap()
                    .gap(scaled(&z, 5.))
                    .px(scaled(&z, 5.))
                    .py(scaled(&z, 3.))
                    .bg(theme_color(SURFACE_RAISED))
                    .border_l(scaled(&z, 2.))
                    .border_l_color(theme_color(ACCENT))
                    .child(check_cell(
                        &z,
                        move || t!("local.select_visible"),
                        move || match count() {
                            0 => Checked::False,
                            n if n == total() => Checked::True,
                            _ => Checked::Mixed,
                        },
                        move |_| {
                            if count() == total() {
                                self.clear()
                            } else {
                                self.all()
                            }
                        },
                    ))
                    .child(
                        pix(
                            move || t!("local.selection", n = count(), total = total()),
                            11.,
                            TEXT,
                            &z,
                        )
                        .max_w(percentage(1.0)),
                    )
                    .child(button(
                        &z,
                        move || t!("local.invert"),
                        true,
                        move || self.invert(),
                    ))
                    .child(button(
                        &z,
                        move || t!("local.batch_clear"),
                        true,
                        move || self.clear(),
                    ))
                    .child(dynamic(move || {
                        let mut group = wrap_row(&z, 4.);
                        let selected = self.keys.get();
                        let targets: Vec<_> = visible.with(|rows| {
                            rows.iter()
                                .filter(|r| selected.contains(&r.focus_key()))
                                .filter_map(|r| r.target.clone())
                                .collect()
                        });
                        let busy = owner.mod_files_busy()
                            || owner.profiles.is_busy()
                            || owner.dependency_prompt.get().is_some();
                        for enabled in [true, false] {
                            let ui = owner.clone();
                            let items: Vec<_> = targets
                                .iter()
                                .filter(|t| t.enabled() != enabled)
                                .cloned()
                                .collect();
                            let n = items.len();
                            group = group.child(button(
                                &z,
                                move || {
                                    t!(
                                        if enabled {
                                            "local.enable_n"
                                        } else {
                                            "local.disable_n"
                                        },
                                        n = n
                                    )
                                },
                                n > 0 && !busy,
                                move || ui.set_selected_enabled(items.clone(), enabled),
                            ));
                        }
                        let remove = owner.clone();
                        let keyboard = keys;
                        let n = targets.len();
                        group = group.child(danger_button(
                            &z,
                            move || t!("local.remove_n", n = n),
                            n > 0 && !busy,
                            move || {
                                remove.request_delete_selected(targets.clone());
                                keyboard
                                    .bulk_delete
                                    .replace(remove.delete_prompt.get_untracked().is_some());
                            },
                        ));
                        group
                    }))
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ranges_follow_filtered_order_in_both_directions() {
        let order = ["a", "c", "b", "d"].map(str::to_owned);
        let mut keys = BTreeSet::new();
        change(&mut keys, &order, None, "b", false);
        change(&mut keys, &order, Some("b"), "a", true);
        assert_eq!(keys, BTreeSet::from(["a", "b", "c"].map(str::to_owned)));
        change(&mut keys, &order, Some("a"), "c", true);
        assert_eq!(keys, BTreeSet::from(["b".to_owned()]));
        change(&mut keys, &order, Some("gone"), "d", true);
        assert_eq!(keys, BTreeSet::from(["b", "d"].map(str::to_owned)));
        change(&mut keys, &order, None, "hidden", false);
        assert_eq!(keys.len(), 2);
    }
}
