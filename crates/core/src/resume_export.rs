//! Export: the canonical document to PDF, DOCX and plain text.
//!
//! # Why these tools
//!
//! The brief leaves the choice open and asks for it to be justified. The stack
//! is Rust plus Next.js with no server-side browser, so the choices were:
//!
//! - **Pure Rust** (`printpdf`, `docx-rs`): no system binary, no headless
//!   Chromium, no font installation. The same binary produces the file on any
//!   machine, and the build has one fewer moving part.
//! - **Server-side browser print**: the reader would go through a print dialog
//!   for a file they did not ask to print, and the file would be a picture of a
//!   page. That last part is disqualifying on its own: an ATS parser reads
//!   *text*, and a rasterised page has none.
//! - **Shelling out to LibreOffice or pandoc**: a 200 MB system dependency for
//!   two files, and two different binaries depending on the format.
//!
//! The text in these files is real text in a text content stream, which is the
//! property "loads in common ATS parsers" actually means. The test proves it
//! rather than assuming it: the PDF is written, its text is read back out, and
//! asserted on.
//!
//! The PDF uses printpdf's built-in Helvetica, so no font file ships. That
//! costs the "handsome font" of a designed template, which is the right trade
//! for the format whose whole job is to survive a parser.

use crate::resume_doc::ResumeDoc;

#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    #[error("the pdf could not be written: {0}")]
    Pdf(String),
    #[error("the docx could not be written: {0}")]
    Docx(String),
}

/// Plain text, one line per entry.
pub fn to_txt(doc: &ResumeDoc) -> String {
    crate::resume_template::render_text(doc)
}

/// A PDF of the document: A4, one column, Helvetica.
///
/// Pagination is explicit rather than automatic, because a resume that
/// silently drops its last section off the page is worse than one that runs
/// onto a second sheet.
pub fn to_pdf(doc: &ResumeDoc) -> Result<Vec<u8>, ExportError> {
    use printpdf::*;

    const TOP: Mm = Mm(277.0);
    const BOTTOM: Mm = Mm(15.0);
    const LEFT: Mm = Mm(20.0);
    const LINE: Mm = Mm(5.4);

    let (pdf, page, layer) = PdfDocument::new("Resume", Mm(210.0), Mm(297.0), "Resume");
    let font = pdf
        .add_builtin_font(BuiltinFont::Helvetica)
        .map_err(|e| ExportError::Pdf(e.to_string()))?;
    let bold = pdf
        .add_builtin_font(BuiltinFont::HelveticaBold)
        .map_err(|e| ExportError::Pdf(e.to_string()))?;

    // `get_layer` hands back a cheap handle, and `add_page` returns the indexes
    // of the page it made, so crossing the bottom margin is a swap of one
    // handle rather than a restructure. Written as a loop for exactly that
    // reason: the alternative (a closure capturing the layer) cannot borrow
    // across the swap.
    let mut layer = pdf.get_page(page).get_layer(layer);
    let mut y = TOP;

    let next_page = |y: &mut Mm, layer: &mut PdfLayerReference| {
        let (page_index, layer_index) = pdf.add_page(Mm(210.0), Mm(297.0), "Resume");
        *layer = pdf.get_page(page_index).get_layer(layer_index);
        *y = TOP;
    };

    /// One line of text at the pen position.
    macro_rules! line {
        ($text:expr, $size:expr, $font:expr) => {{
            layer.use_text($text, $size, LEFT, y, $font);
            y = Mm(y.0 - LINE.0);
            if y.0 < BOTTOM.0 {
                next_page(&mut y, &mut layer);
            }
        }};
    }

    /// A heading: bold, and a little air above.
    macro_rules! heading {
        ($text:expr) => {{
            y = Mm(y.0 - Mm(3.0).0);
            layer.use_text($text, 11.0, LEFT, y, &bold);
            y = Mm(y.0 - Mm(6.0).0);
            if y.0 < BOTTOM.0 {
                next_page(&mut y, &mut layer);
            }
        }};
    }

    line!(doc.contact.name.clone(), 18.0, &bold);
    let mut contact: Vec<String> = vec![doc.contact.email.clone()];
    if let Some(phone) = &doc.contact.phone {
        contact.push(phone.clone());
    }
    for link in &doc.contact.links {
        contact.push(link.clone());
    }
    if !contact.is_empty() {
        line!(contact.join("  ·  "), 9.5, &font);
    }

    if !doc.about.is_empty() {
        heading!("Summary");
        for line in wrap(&doc.about, 92) {
            line!(line, 10.5, &font);
        }
    }

    for section in &doc.sections {
        heading!(section.title.clone());
        for entry in &section.entries {
            let title = if entry.subtitle.is_empty() {
                entry.title.clone()
            } else {
                format!("{} — {}", entry.title, entry.subtitle)
            };
            line!(title, 11.0, &bold);
            if let Some(dates) = &entry.dates {
                line!(dates.clone(), 9.5, &font);
            }
            if !entry.detail.is_empty() {
                for line in wrap(&entry.detail, 92) {
                    line!(line, 10.5, &font);
                }
            }
            if !entry.marks.is_empty() {
                line!(format!("Marks: {}", entry.marks), 10.5, &font);
            }
        }
    }

    pdf.save_to_bytes()
        .map_err(|e| ExportError::Pdf(e.to_string()))
}

/// Wrap at a character count, breaking on spaces where possible.
///
/// A resume paragraph that runs off the page edge is a PDF nobody can read;
/// printpdf has no layout engine, so the wrapping is ours.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            if line.is_empty() {
                line.push_str(word);
            } else if line.chars().count() + 1 + word.chars().count() <= width {
                line.push(' ');
                line.push_str(word);
            } else {
                lines.push(std::mem::take(&mut line));
                line.push_str(word);
            }
        }
        lines.push(line);
    }
    lines
}

/// A DOCX of the document.
pub fn to_docx(doc: &ResumeDoc) -> Result<Vec<u8>, ExportError> {
    use docx_rs::*;

    let mut paragraphs: Vec<Paragraph> = Vec::new();

    // The name is Heading 1 so Word's navigation pane and any parser that
    // looks for a title both find the same thing.
    paragraphs.push(
        Paragraph::new().style("Heading1").add_run(
            Run::new()
                .add_text(doc.contact.name.clone())
                .bold()
                .size(32),
        ),
    );

    let mut contact = doc.contact.email.clone();
    if let Some(phone) = &doc.contact.phone {
        contact.push_str("  ·  ");
        contact.push_str(phone);
    }
    for link in &doc.contact.links {
        contact.push_str("  ·  ");
        contact.push_str(link);
    }
    if !contact.is_empty() {
        paragraphs.push(Paragraph::new().add_run(Run::new().add_text(contact).size(20)));
    }

    if !doc.about.is_empty() {
        paragraphs.push(Paragraph::new().add_run(Run::new().add_text("Summary").bold().size(24)));
        paragraphs.push(Paragraph::new().add_run(Run::new().add_text(doc.about.clone()).size(20)));
    }

    for section in &doc.sections {
        paragraphs.push(
            Paragraph::new().add_run(Run::new().add_text(section.title.clone()).bold().size(24)),
        );
        for entry in &section.entries {
            let mut title = entry.title.clone();
            if !entry.subtitle.is_empty() {
                title.push_str(" — ");
                title.push_str(&entry.subtitle);
            }
            paragraphs.push(Paragraph::new().add_run(Run::new().add_text(title).bold().size(22)));
            if let Some(dates) = &entry.dates {
                paragraphs
                    .push(Paragraph::new().add_run(Run::new().add_text(dates.clone()).size(20)));
            }
            if !entry.detail.is_empty() {
                paragraphs.push(
                    Paragraph::new().add_run(Run::new().add_text(entry.detail.clone()).size(20)),
                );
            }
            if !entry.marks.is_empty() {
                paragraphs.push(
                    Paragraph::new().add_run(
                        Run::new()
                            .add_text(format!("Marks: {}", entry.marks))
                            .size(20),
                    ),
                );
            }
        }
    }

    // `Docx` owns the document plus its relationships; `pack` streams the zip.
    let document = paragraphs
        .into_iter()
        .fold(Document::new(), |doc, p| doc.add_paragraph(p));
    let docx = Docx::new().document(document);
    let mut bytes = Vec::new();
    docx.pack(std::io::Cursor::new(&mut bytes))
        .map_err(|e| ExportError::Docx(e.to_string()))?;
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile_doc::{Entry, MarksKind, ProfileDoc};
    use crate::resume_doc::{build_resume, LearnedSkill, ResumeOptions};

    fn entry(title: &str) -> Entry {
        Entry {
            id: String::new(),
            title: title.into(),
            subtitle: String::new(),
            detail: String::new(),
            start: String::new(),
            end: String::new(),
            ongoing: false,
            marks: String::new(),
            marks_kind: MarksKind::None,
            upload_id: None,
            include: true,
        }
    }

    fn sample() -> ResumeDoc {
        let mut profile = ProfileDoc::default();
        profile.contact.name = "Asha Menon".into();
        profile.contact.email = "asha@example.com".into();
        profile.about = "Backend student interested in distributed systems.".into();
        profile.entries_mut("education").push(Entry {
            id: "e1".into(),
            title: "Anna University".into(),
            subtitle: "B.E. Computer Science".into(),
            start: "2022".into(),
            end: "2026".into(),
            ..entry("")
        });
        build_resume(
            &profile,
            &[LearnedSkill {
                name: "Rust".into(),
                completed_at: Some("2026-09-14T10:00:00Z".into()),
            }],
            ResumeOptions::default(),
            "2026-01-01",
        )
    }

    #[test]
    fn the_text_export_carries_the_whole_document() {
        let text = to_txt(&sample());
        assert!(text.starts_with("Asha Menon\n"));
        assert!(text.contains("asha@example.com"));
        assert!(text.contains("EDUCATION"));
        assert!(text.contains("Anna University"));
        assert!(text.contains("SKILLS"));
    }

    #[test]
    fn a_pdf_is_written_and_its_text_can_be_read_back() {
        // The property "loads in common ATS parsers" means the text is TEXT.
        // This writes the file, extracts the text the way a parser does, and
        // asserts on what came out.
        let bytes = to_pdf(&sample()).expect("pdf");
        assert!(bytes.starts_with(b"%PDF-"), "it is a pdf");
        assert!(bytes.len() > 1000, "{} bytes", bytes.len());
        let text = extract_pdf_text(&bytes);
        assert!(text.contains("Asha Menon"), "name: {text}");
        assert!(text.contains("Anna University"), "entry: {text}");
        assert!(text.contains("asha@example.com"), "contact: {text}");
        assert!(text.contains("Rust"), "learned skill: {text}");
        assert!(text.contains("Completed 2026-09-14"), "{text}");
    }

    #[test]
    fn an_empty_document_still_produces_a_valid_pdf() {
        let doc = build_resume(
            &ProfileDoc::default(),
            &[],
            ResumeOptions::default(),
            "2026-01-01",
        );
        let bytes = to_pdf(&doc).expect("a pdf for an empty document");
        assert!(bytes.starts_with(b"%PDF-"));
    }

    #[test]
    fn a_docx_is_a_zip_containing_word_document_xml() {
        let bytes = to_docx(&sample()).expect("docx");
        assert!(bytes.starts_with(b"PK"), "a docx is a zip");
        assert!(bytes.len() > 1000, "{} bytes", bytes.len());
        // The zip stores entry names uncompressed in its central directory, so
        // this asserts the part every DOCX reader opens first exists.
        let names = String::from_utf8_lossy(&bytes);
        assert!(names.contains("word/document.xml"), "no document part");
        assert!(
            names.contains("[Content_Types].xml"),
            "no content types part"
        );
    }

    #[test]
    fn the_private_fields_stay_out_of_every_export() {
        let mut profile = ProfileDoc::default();
        profile.contact.name = "Asha".into();
        profile.contact.email = "a@b.co".into();
        profile.contact.phone = "+91 90000 00000".into();
        profile.contact.photo_upload_id = Some("photo-id".into());
        profile.entries_mut("education").push(Entry {
            title: "Degree".into(),
            marks: "8.4".into(),
            marks_kind: MarksKind::Cgpa,
            ..entry("")
        });
        let doc = build_resume(&profile, &[], ResumeOptions::default(), "2026-01-01");
        let text = to_txt(&doc);
        assert!(!text.contains("90000"), "the phone leaked");
        assert!(!text.contains("8.4"), "the marks leaked");
        assert!(!text.contains("photo-id"), "the photo leaked");
        // And the PDF, extracted the way a parser reads it.
        let extracted = extract_pdf_text(&to_pdf(&doc).unwrap());
        assert!(
            !extracted.contains("90000"),
            "the phone leaked: {extracted}"
        );
        assert!(!extracted.contains("8.4"), "the marks leaked: {extracted}");
    }

    #[test]
    fn wrapping_breaks_long_paragraphs_on_spaces() {
        let lines = wrap("the quick brown fox jumps over the lazy dog", 12);
        assert!(lines.len() > 1, "{lines:?}");
        for line in &lines {
            assert!(line.chars().count() <= 12, "{line}");
        }
        // A single word longer than the width is kept whole rather than
        // chopped: a URL in a resume must stay a URL.
        let lines = wrap("https://github.com/somebody/some-long-project", 10);
        assert_eq!(lines, vec!["https://github.com/somebody/some-long-project"]);
    }

    /// Extract the text from a PDF the way a parser does.
    ///
    /// `lopdf` reads the content streams and the font encoding; the test asserts
    /// on the result, which is the only honest check that the PDF carries text.
    /// Nothing in the product needs to read a PDF back, so it lives here rather
    /// than behind a feature flag.
    fn extract_pdf_text(bytes: &[u8]) -> String {
        use lopdf::Document;
        let doc = Document::load_mem(bytes).expect("a loadable pdf");
        let mut out = String::new();
        for (page_id, _) in doc.get_pages() {
            if let Ok(text) = doc.extract_text(&[page_id]) {
                out.push_str(&text);
                out.push('\n');
            }
        }
        out
    }
}
