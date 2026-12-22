//! Turning portfolio sources into the plain text the model actually reads.

use crate::browser::BrowserManager;
use crate::error::{AppError, Result};
use crate::store::db::now;
use crate::store::models::ProfileSource;
use scraper::{Html, Node};
use serde::Serialize;
use sqlx::SqlitePool;
use std::path::Path;

#[derive(Debug, Default, Serialize)]
pub struct ExtractReport {
    pub extracted: usize,
    pub skipped_already_done: usize,
    /// File types with no text extractor yet, named so the user knows which.
    pub unsupported: Vec<String>,
    pub failed: Vec<String>,
}

/// Fill in `extracted_text` for every source that lacks it.
pub async fn run(
    browser: &BrowserManager,
    pool: &SqlitePool,
    sources: &[ProfileSource],
) -> Result<ExtractReport> {
    let mut report = ExtractReport::default();

    for src in sources {
        if src.extracted_text.as_deref().is_some_and(|t| !t.trim().is_empty()) {
            report.skipped_already_done += 1;
            continue;
        }

        let text = match src.kind.as_str() {
            "url" => {
                let Some(url) = src.location.as_deref() else {
                    continue;
                };
                // Through the browser rather than a bare HTTP GET so a
                // portfolio that renders client-side still yields text.
                match browser.load_html(url).await {
                    Ok(html) => Ok(html_to_text(&html)),
                    Err(e) => Err(format!("{}: {e}", src.label)),
                }
            }
            "file" => {
                let Some(path) = src.location.as_deref() else {
                    continue;
                };
                match read_text_file(Path::new(path)).await {
                    Ok(Some(text)) => Ok(text),
                    Ok(None) => {
                        report.unsupported.push(src.label.clone());
                        continue;
                    }
                    Err(e) => Err(format!("{}: {e}", src.label)),
                }
            }
            // Pasted text with no content is simply empty.
            _ => continue,
        };

        match text {
            Ok(text) if !text.trim().is_empty() => {
                sqlx::query(
                    "UPDATE profile_source SET extracted_text = ?, extracted_at = ? WHERE id = ?",
                )
                .bind(&text)
                .bind(now())
                .bind(src.id)
                .execute(pool)
                .await?;
                report.extracted += 1;
            }
            Ok(_) => report.failed.push(format!("{}: no readable text", src.label)),
            Err(e) => report.failed.push(e),
        }
    }

    Ok(report)
}

/// Read a portfolio file as plain text.
///
/// Returns Ok(None) only for a format we have no reader for, or for a PDF
/// that holds no text layer (a scan), rather than
/// writing their raw bytes into the prompt as mojibake.
async fn read_text_file(path: &Path) -> std::result::Result<Option<String>, AppError> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();

    match ext.as_str() {
        "txt" | "md" | "markdown" | "text" | "json" | "csv" => {
            Ok(Some(tokio::fs::read_to_string(path).await?))
        }
        "html" | "htm" => Ok(Some(html_to_text(&tokio::fs::read_to_string(path).await?))),
        "docx" => {
            let bytes = tokio::fs::read(path).await?;
            // Parsing is CPU-bound and a long CV can take a moment; keep it
            // off the async runtime's worker.
            let text =
                tokio::task::spawn_blocking(move || super::docs::extract_docx(&bytes))
                    .await
                    .map_err(|e| AppError::Other(e.to_string()))??;
            Ok(Some(text))
        }
        "pdf" => {
            let bytes = tokio::fs::read(path).await?;
            let text = tokio::task::spawn_blocking(move || super::docs::extract_pdf(&bytes))
                .await
                .map_err(|e| AppError::Other(e.to_string()))??;
            Ok(Some(text))
        }
        _ => Ok(None),
    }
}

/// Visible text from an HTML document: skips script, style and other
/// non-rendered subtrees, which a naive `.text()` would otherwise paste
/// straight into the prompt.
pub fn html_to_text(html: &str) -> String {
    const SKIP: [&str; 7] = ["script", "style", "noscript", "svg", "head", "iframe", "template"];

    let doc = Html::parse_document(html);
    let mut out = String::new();

    for node in doc.tree.nodes() {
        let Node::Text(text) = node.value() else {
            continue;
        };
        let hidden = node
            .ancestors()
            .any(|a| matches!(a.value(), Node::Element(e) if SKIP.contains(&e.name())));
        if hidden {
            continue;
        }
        let chunk = text.trim();
        if chunk.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(chunk);
    }

    out
}

#[cfg(test)]
mod tests {
    use super::html_to_text;

    #[test]
    fn keeps_visible_text() {
        let html = "<html><body><h1>Ian</h1><p>Full-stack dev</p></body></html>";
        assert_eq!(html_to_text(html), "Ian Full-stack dev");
    }

    #[test]
    fn drops_script_and_style_contents() {
        let html = r#"<html><head><title>T</title><style>.a{color:red}</style></head>
            <body><script>var secret = 1;</script><p>Visible</p></body></html>"#;
        let text = html_to_text(html);
        assert_eq!(text, "Visible");
        assert!(!text.contains("secret"));
        assert!(!text.contains("color"));
    }

    #[test]
    fn collapses_layout_whitespace() {
        let html = "<body><p>  a  </p>\n\n<p>\tb\t</p></body>";
        assert_eq!(html_to_text(html), "a b");
    }

    #[test]
    fn empty_document_yields_empty_string() {
        assert_eq!(html_to_text("<html><body></body></html>"), "");
    }
}
