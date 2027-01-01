//! Display-only Markdown using the existing native TextView.
use super::{body_font_family, pix, scaled};
use crate::{app_state::Ui, palette::*};
use nsh_base::{MarkdownOptions, TextViewLinkPressEvent, text_view};
use nsh_core::prelude::*;

pub(crate) fn markdown(ui: Ui, body: SharedString) -> impl IntoElement {
    let z = ui.zoom;
    let browser = ui.clone();
    let artwork = ui.clone();
    text_view()
        .markdown(Some(body))
        .options(safe_options())
        .on_link_press(move |event: &TextViewLinkPressEvent| {
            browser.open_link(&event.url);
        })
        .render_image(
            move |InContext(image, _): &InContext<
                nsh_base::text_view::Image,
                nsh_base::TextViewImageContext,
            >| { render_image(artwork.clone(), image.src.clone(), image.alt.clone()) },
        )
        .selectable(true)
        .font_family(body_font_family())
        .text_size(scaled(&z, 12.0))
        .line_height(scaled(&z, 17.0))
        .text_color(theme_color(TEXT))
}

fn render_image(ui: Ui, source: String, alt: String) -> View {
    let z = ui.zoom;
    let paths = ui.description_images;
    let failed = signal(false);
    let loading = signal(false);
    let allowed = cuprum_core::cur::images::allowed(&source);
    view()
        .flex_col()
        .gap(scaled(&z, 4.0))
        .child(pix(move || alt.clone(), 11.0, TEXT_MUTED, &z))
        .child(dynamic(move || {
            if let Some(path) = paths.with(|entries| entries.get(&source).cloned()) {
                let key = source.clone();
                return view().child(
                    image(path)
                        .w(scaled(&z, 280.0))
                        .h(scaled(&z, 180.0))
                        .object_fit(ResizeMode::Contain)
                        .on_error(move |_: &str| {
                            paths.update(|entries| {
                                entries.remove(&key);
                            });
                            failed.set(true);
                        }),
                );
            }
            let source = source.clone();
            let ui = ui.clone();
            let enabled = allowed && !loading.get();
            view().child(super::button(
                &z,
                move || {
                    if !allowed || failed.get() {
                        t!("cur.image_unavailable")
                    } else if loading.get() {
                        t!("browser.document_loading")
                    } else {
                        t!("cur.load_image")
                    }
                },
                enabled,
                move || {
                    let source = source.clone();
                    let root = std::path::PathBuf::from(&ui.app_data);
                    let github_proxy = ui.settings.get_untracked().github_proxy_fallback;
                    let key = source.clone();
                    loading.set(true);
                    ui.spawn_worker(async move {
                        let loaded = blocking(move || {
                            cuprum_core::cur::images::fetch(&root, &source, github_proxy)
                        })
                        .await
                        .ok()
                        .flatten();
                        if let Some(path) = loaded {
                            paths.update(|entries| {
                                entries.insert(key, path);
                            });
                        } else {
                            failed.try_set(true);
                        }
                        loading.try_set(false);
                    });
                },
            ))
        }))
}

fn safe_options() -> MarkdownOptions {
    MarkdownOptions {
        html: false,
        math: false,
        alerts: false,
        links: true,
        images: true,
        ..MarkdownOptions::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_base::text_view::Parser;

    #[test]
    fn ignores_active_html_and_keeps_markdown_text() {
        let options = safe_options();
        assert!(!options.html && !options.mdx && !options.math);
        let doc = Parser::new()
            .options(options)
            .markdown("# Title\n\n<script>alert(1)</script>\n\n**safe**");
        let rendered = format!("{doc:?}");
        assert!(rendered.contains("Title"));
        assert!(rendered.contains("safe"));
        assert!(rendered.contains("<script>"));
    }
}
