//! Text extraction from resume and portfolio file formats.
//!
//! The original plan was to post PDFs to Claude as base64 `document` blocks
//! and skip a parser dependency. That stopped being right once the app grew
//! OpenAI-compatible providers: `document` blocks are Anthropic-only, so a
//! MiniMax or local-model user would silently get no portfolio at all.
//! Extracting locally works for every provider, costs no tokens, happens
//! once instead of per request, and can be tested against fixtures.

use crate::error::{AppError, Result};
use quick_xml::events::Event;
use quick_xml::Reader;
use std::io::Read;

/// Below this, a PDF almost certainly holds scanned images rather than text.
/// Reporting that honestly beats handing the model a few stray ligatures.
const MIN_PDF_CHARS: usize = 40;

/// Extract the visible text of a .docx.
///
/// A .docx is a zip; the body lives in `word/document.xml` as `<w:t>` runs
/// inside `<w:p>` paragraphs. Only those two carry meaning for us — styling,
/// revision history, and comments are all noise to a language model.
pub fn extract_docx(bytes: &[u8]) -> Result<String> {
    let reader = std::io::Cursor::new(bytes);
    let mut zip = zip::ZipArchive::new(reader)
        .map_err(|e| AppError::Other(format!("not a readable .docx: {e}")))?;

    let mut xml = String::new();
    zip.by_name("word/document.xml")
        .map_err(|_| {
            AppError::Other("no word/document.xml inside — is this really a .docx?".into())
        })?
        .read_to_string(&mut xml)?;

    docx_xml_to_text(&xml)
}

fn docx_xml_to_text(xml: &str) -> Result<String> {
    let mut reader = Reader::from_str(xml);
    let mut out = String::new();
    let mut in_text = false;
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => match local_name(e.name().as_ref()) {
                "t" => in_text = true,
                "tab" => out.push('\t'),
                _ => {}
            },
            Ok(Event::Empty(e)) => match local_name(e.name().as_ref()) {
                // Both are self-closing, so they never reach the Start arm.
                "br" | "cr" => out.push('\n'),
                "tab" => out.push('\t'),
                _ => {}
            },
            Ok(Event::End(e)) => match local_name(e.name().as_ref()) {
                "t" => in_text = false,
                // A paragraph is the only reliable line boundary in the
                // format; without this the whole CV collapses into one line.
                "p" => out.push('\n'),
                _ => {}
            },
            Ok(Event::Text(e)) if in_text => out.push_str(&e.xml10_content()),
            // quick-xml reports each `&...;` as its own event rather than
            // inlining it, so without this arm every ampersand in the CV
            // silently disappears — "R&D" becomes "RD".
            Ok(Event::GeneralRef(e)) if in_text => {
                if let Some(ch) = e
                    .resolve_char_ref()
                    .map_err(|e| AppError::Other(format!("bad character reference: {e}")))?
                {
                    out.push(ch);
                } else if let Some(text) = quick_xml::escape::resolve_predefined_entity(&e) {
                    out.push_str(text);
                }
                // A custom DTD entity resolves to nothing we can know; drop
                // it rather than emit `&name;` into the model's input.
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(AppError::Other(format!("malformed .docx xml: {e}"))),
            _ => {}
        }
        buf.clear();
    }

    Ok(collapse_blank_lines(&out))
}

/// `w:t` arrives as the qualified name; we only care about the local part.
fn local_name(name: &str) -> &str {
    match name.rfind(':') {
        Some(i) => &name[i + 1..],
        None => name,
    }
}

/// Extract the text layer of a PDF.
///
/// A PDF with no text layer is a scan. That is a different problem from an
/// unreadable file — it needs OCR, and the only honest thing to do is say
/// so rather than pass a handful of stray glyphs off as a portfolio.
pub fn extract_pdf(bytes: &[u8]) -> Result<String> {
    // pdf-extract panics rather than erroring on a number of malformed
    // files. A bad resume must not take the whole app down with it.
    let extracted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        pdf_extract::extract_text_from_mem(bytes)
    }));

    let text = match extracted {
        Ok(Ok(t)) => t,
        Ok(Err(e)) => return Err(AppError::Other(format!("could not read the PDF: {e}"))),
        Err(_) => {
            return Err(AppError::Other(
                "the PDF parser crashed on this file — it may be corrupt or use an \
                 unusual encoding"
                    .into(),
            ))
        }
    };

    let text = collapse_blank_lines(&text);
    if text.chars().filter(|c| !c.is_whitespace()).count() < MIN_PDF_CHARS {
        return Err(AppError::Other(
            "this PDF has no text layer, so it is almost certainly a scan. \
             Export a text PDF from the original document, or paste the text \
             into the portfolio panel instead."
                .into(),
        ));
    }
    Ok(text)
}

/// Trim trailing spaces and squeeze runs of blank lines, so paragraph breaks
/// survive but the token bill does not carry the whitespace.
fn collapse_blank_lines(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut blanks = 0;
    for line in s.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            blanks += 1;
            if blanks > 1 {
                continue;
            }
        } else {
            blanks = 0;
        }
        out.push_str(line);
        out.push('\n');
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    const DOCX: &[u8] = include_bytes!("../../tests/fixtures/resume.docx");
    const PDF: &[u8] = include_bytes!("../../tests/fixtures/resume.pdf");
    const SCANNED: &[u8] = include_bytes!("../../tests/fixtures/scanned.pdf");

    #[test]
    fn reads_the_text_of_a_docx() {
        let text = extract_docx(DOCX).expect("parse");
        assert!(text.contains("Juan dela Cruz"), "{text}");
        assert!(text.contains("Senior Front-End Developer"), "{text}");
    }

    #[test]
    fn joins_runs_that_word_split_mid_sentence() {
        // Word splits a sentence across runs at every formatting or
        // spell-check boundary; a naive per-run read loses the spaces.
        let text = extract_docx(DOCX).expect("parse");
        assert!(text.contains("React & TypeScript specialist"), "{text}");
    }

    #[test]
    fn resolves_xml_entities() {
        // "R&D" and "AT&T" are ordinary CV content and arrive as `&amp;`.
        let text = extract_docx(DOCX).expect("parse");
        assert!(text.contains("R&D at Acme"), "{text}");
        assert!(!text.contains("&amp;"), "entities left unresolved: {text}");
    }

    #[test]
    fn paragraphs_stay_on_separate_lines() {
        // Without this the entire CV collapses into one line and the model
        // loses every structural cue.
        let text = extract_docx(DOCX).expect("parse");
        let lines: Vec<_> = text.lines().collect();
        assert!(lines.len() >= 5, "collapsed into {} lines: {text:?}", lines.len());
        assert_eq!(lines[0], "Juan dela Cruz");
        assert_eq!(lines[1], "Senior Front-End Developer");
    }

    #[test]
    fn tabs_and_line_breaks_survive() {
        let text = extract_docx(DOCX).expect("parse");
        assert!(text.contains("Tab:\tafter tab"), "{text:?}");
        assert!(text.contains("Line one\nline two"), "{text:?}");
    }

    #[test]
    fn a_file_that_is_not_a_docx_errors_clearly() {
        let err = extract_docx(b"this is plain text, not a zip").unwrap_err().to_string();
        assert!(err.contains("not a readable .docx"), "{err}");
    }

    #[test]
    fn a_zip_without_a_document_part_errors_clearly() {
        let mut buf = Vec::new();
        {
            let mut z = zip::ZipWriter::new(std::io::Cursor::new(&mut buf));
            z.start_file::<_, ()>("hello.txt", Default::default()).unwrap();
            std::io::Write::write_all(&mut z, b"hi").unwrap();
            z.finish().unwrap();
        }
        let err = extract_docx(&buf).unwrap_err().to_string();
        assert!(err.contains("word/document.xml"), "{err}");
    }

    #[test]
    fn reads_the_text_of_a_pdf() {
        let text = extract_pdf(PDF).expect("parse");
        assert!(text.contains("Juan dela Cruz"), "{text}");
        assert!(text.contains("React and TypeScript specialist"), "{text}");
        assert!(text.contains("Acme Corp 2019-2024"), "{text}");
    }

    #[test]
    fn a_scanned_pdf_says_it_needs_ocr_rather_than_returning_noise() {
        let err = extract_pdf(SCANNED).unwrap_err().to_string();
        assert!(err.contains("no text layer"), "{err}");
        assert!(err.contains("scan"), "{err}");
    }

    #[test]
    fn a_corrupt_pdf_is_an_error_not_a_crash() {
        // pdf-extract panics on some malformed input; the catch_unwind must
        // turn that into an error rather than taking the app down.
        let err = extract_pdf(b"%PDF-1.4\nnot really a pdf at all").unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("PDF"), "{msg}");
    }

    #[test]
    fn blank_line_runs_are_squeezed_but_breaks_are_kept() {
        assert_eq!(collapse_blank_lines("a\n\n\n\nb"), "a\n\nb");
        assert_eq!(collapse_blank_lines("  a  \n  b  "), "a\n  b");
        assert_eq!(collapse_blank_lines("\n\n\n"), "");
    }

    #[test]
    fn namespaced_tags_resolve_to_their_local_name() {
        assert_eq!(local_name("w:t"), "t");
        assert_eq!(local_name("t"), "t");
    }
}
