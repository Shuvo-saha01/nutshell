//! Markdown → HTML (built in), and → PDF/DOCX/ODT via LibreOffice.

use std::path::Path;

use pulldown_cmark::{html, Options, Parser};

use crate::conversion::{ConvertError, Ctx, Produced};

const STYLE: &str = r#"body{font-family:"Liberation Sans","DejaVu Sans",Arial,sans-serif;line-height:1.55;max-width:46em;margin:2em auto;padding:0 1em;color:#1d1d1f}
h1,h2,h3{line-height:1.25}code,pre{font-family:"Liberation Mono","DejaVu Sans Mono",monospace;background:#f4f4f5}
pre{padding:.8em;overflow:auto}table{border-collapse:collapse}td,th{border:1px solid #ccc;padding:.3em .6em}
blockquote{border-left:3px solid #ccc;margin-left:0;padding-left:1em;color:#555}img{max-width:100%}"#;

pub fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

pub fn render(markdown: &str, title: &str, base: Option<&Path>) -> String {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);
    opts.insert(Options::ENABLE_FOOTNOTES);
    let mut body = String::new();
    html::push_html(&mut body, Parser::new_ext(markdown, opts));
    #[cfg(unix)]
    let base = base.map(|b| format!("file://{}/", b.display()));
    #[cfg(windows)]
    let base = base.map(|b| format!("{}/", super::office::file_url(b)));
    let base = base.map(|url| format!("<base href=\"{}\">", escape(&url))).unwrap_or_default();
    format!(
        "<!DOCTYPE html>\n<html><head><meta charset=\"utf-8\">{base}<title>{}</title><style>{STYLE}</style></head><body>\n{body}</body></html>\n",
        escape(title)
    )
}

pub async fn convert(ctx: &Ctx, input: &Path, to: &str) -> Result<Vec<Produced>, ConvertError> {
    ctx.report(None, "Rendering Markdown");
    let text = super::sheet::read_text(input)?;
    let title = input.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let html_path = ctx.subdir("md")?.join(format!("{}.html", super::super::output::sanitize_stem(&title)));
    // For HTML output, relative links keep working next to the source. For
    // LibreOffice, a <base> lets it find images relative to the original file.
    let base = if to == "html" { None } else { input.parent() };
    std::fs::write(&html_path, render(&text, &title, base))?;
    if to == "html" {
        return Ok(Produced::single(html_path));
    }
    super::office::convert(ctx, &html_path, "md", to).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_tables_and_escapes_title() {
        let html = render("# Hi\n\n| a | b |\n|---|---|\n| 1 | 2 |\n", "<x>", None);
        assert!(html.contains("<h1>Hi</h1>"));
        assert!(html.contains("<table>"));
        assert!(html.contains("<title>&lt;x&gt;</title>"));
    }
}
