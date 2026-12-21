//! Shared catalogue image, placeholder and error handling.
use crate::app_state::Ui;
use crate::components::pix;
use crate::palette::*;
use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

pub(super) fn catalogue_cover(
    z: &Signal<u8>,
    source: impl Fn() -> Option<String> + 'static,
    ui: &Ui,
    slot: View,
    fit: ResizeMode,
) -> View {
    let z = *z;
    let artwork = Artwork::new(ui, source);
    slot.w_full()
        .flex_shrink_0()
        .overflow_hidden()
        .bg(theme_color(SURFACE_RAISED))
        .child(
            when(move || artwork.available(), move || artwork.image(fit)).otherwise(move || {
                view()
                    .absolute()
                    .w_full()
                    .h_full()
                    .items_center()
                    .justify_center()
                    .child(pix(move || t!("nexus.no_cover"), 10.0, TEXT_MUTED, &z))
            }),
        )
}

#[derive(Clone, Copy)]
pub(super) struct Artwork {
    path: Memo<Option<String>>,
    failed: Signal<Option<String>>,
}

impl Artwork {
    pub(super) fn new(ui: &Ui, source: impl Fn() -> Option<String> + 'static) -> Self {
        let ui = ui.clone();
        Self {
            path: computed(move || source().and_then(|source| ui.catalogue_cover_path(&source))),
            failed: signal(None),
        }
    }

    pub(super) fn available(self) -> bool {
        self.path
            .with(|path| path.is_some() && self.failed.with(|failed| failed != path))
    }

    pub(super) fn image(self, fit: ResizeMode) -> impl IntoElement {
        image(move || ImageSrc::from(self.path.get().unwrap_or_default()))
            .absolute()
            .w_full()
            .h_full()
            .object_fit(fit)
            .on_error(move |_: &str| self.failed.set(self.path.get()))
    }
}
