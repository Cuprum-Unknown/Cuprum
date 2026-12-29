//! Clipboard buttons report the result beside the action.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use nsh_core::element::ClipboardWrite;
use nsh_core::prelude::*;

use super::button;

pub fn copy_button(
    z: &Signal<u8>,
    label: &'static str,
    value: impl Fn() -> Option<String> + 'static,
) -> Text {
    let feedback: Signal<Option<&'static str>> = signal(None);
    let generation = Arc::new(AtomicU64::new(0));
    button(
        z,
        move || t!(feedback.get().unwrap_or(label)),
        true,
        move || {
            if let Some(text) = value() {
                let current = generation.fetch_add(1, Ordering::Relaxed) + 1;
                let generation = Arc::clone(&generation);
                let result = set_clipboard_text(text);
                spawn(async move {
                    let status = match result.await {
                        ClipboardWrite::Written => "task.copy_done",
                        ClipboardWrite::Requested => "task.copy_requested",
                        ClipboardWrite::Failed => "task.copy_failed",
                    };
                    if generation.load(Ordering::Relaxed) != current {
                        return;
                    }
                    feedback.try_set(Some(status));
                    timer(Duration::from_secs(2)).await;
                    if generation.load(Ordering::Relaxed) == current {
                        feedback.try_set(None);
                    }
                });
            }
        },
    )
}
