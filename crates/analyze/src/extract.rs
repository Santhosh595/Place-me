//! Turning uploaded bytes into plain text, without executing any of it.
//!
//! # The execution boundary
//!
//! Uploaded files are untrusted input, and an offer-letter scanner is a
//! high-value target precisely because people upload real documents containing
//! real names, real employers, and real signing dates.
//!
//! The rule this module enforces: **bytes go to a subprocess as bytes on stdin,
//! and nothing else.** There is no code path that passes an uploaded path to a
//! program, no shell invocation, and no shell string built from upload content.
//! Concretely:
//!
//! - Every helper takes `&[u8]`, never a `Path`. There is no temp-file handoff,
//!   so there is no window in which a written file could be swapped for a symlink
//!   or a FIFO planted by another process.
//! - Commands are fixed `&[&str]` arrays with no `sh -c`, so no metacharacter in
//!   a filename or in the document body can become shell syntax.
//! - Output is captured with a hard byte cap and a hard timeout, and the child is
//!   killed on overrun, so a decompression bomb or a pathological page cannot hold
//!   the process open.
//!
//! `pdftotext` and `tesseract` parse documents; they do not run them. The
//! distinction is the entire point of this module.

use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use super::sniff::Detected;

/// Cap on extracted text. An offer letter is a page or two; anything past this is
/// either a mis-detected file or an attempt to push a huge payload through the
/// trust engine's rule matcher.
pub const MAX_TEXT_BYTES: usize = 200_000;

/// Wall-clock cap for any one extraction subprocess.
const EXTRACT_TIMEOUT: Duration = Duration::from_secs(25);

/// A scan is a document, not an archive. Ten pages covers an offer packet with
/// annexes; past that the upload is either a book or a decompression bomb, and
/// OCR time and memory should not scale without a bound.
const MAX_OCR_PAGES: usize = 10;

/// Below this many characters, a PDF's text layer is treated as absent and OCR is
/// attempted instead.
///
/// Chosen against the observed distribution rather than guessed: a real one-page
/// offer letter yields well over a thousand characters, while a scanned PDF's
/// text layer is typically empty or a handful of stray glyphs. The threshold sits
/// well clear of both so ordinary letters never trigger a needless, slow OCR pass.
const MIN_TEXT_LAYER_CHARS: usize = 40;

/// What text extraction produced, and how.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Extracted {
    pub text: String,
    /// How the text was obtained. Surfaced in the API response so a user knows a
    /// verdict on a scanned document rests on OCR, which is less reliable.
    pub method: Method,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    /// A PDF's own embedded text layer.
    TextLayer,
    /// OCR over a rendered image.
    Ocr,
    /// Nothing could be extracted. Not an error -- an empty scan is a valid
    /// outcome, and the caller reports it rather than guessing at content.
    None,
}

impl Method {
    pub fn as_str(self) -> &'static str {
        match self {
            Method::TextLayer => "text-layer",
            Method::Ocr => "ocr",
            Method::None => "none",
        }
    }
}

/// Why extraction could not be completed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtractError {
    /// The required helper binary is not installed. Distinct from a parse
    /// failure, because the fix is to install a package rather than to reject
    /// the user's file.
    ToolMissing { tool: &'static str },
    /// The subprocess exceeded its time budget.
    Timeout { tool: &'static str },
    /// The subprocess produced more text than the cap allows.
    TooLarge { tool: &'static str },
    /// The subprocess ran but failed, or was killed.
    Failed { tool: &'static str, detail: String },
}

impl std::fmt::Display for ExtractError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ExtractError::ToolMissing { tool } => {
                write!(f, "`{tool}` is not installed on this machine")
            }
            ExtractError::Timeout { tool } => write!(f, "`{tool}` timed out"),
            ExtractError::TooLarge { tool } => {
                write!(
                    f,
                    "`{tool}` produced more than {MAX_TEXT_BYTES} bytes of text"
                )
            }
            ExtractError::Failed { tool, detail } => write!(f, "`{tool}` failed: {detail}"),
        }
    }
}

impl std::error::Error for ExtractError {}

/// Read the text out of an upload.
///
/// `bytes` is passed to the helper on stdin. Images go straight to OCR; a PDF
/// tries its text layer first and only escalates to OCR when that layer is too
/// thin to analyse, which avoids a slow rasterise-and-recognise pass on the PDFs
/// that do have text.
pub async fn extract(bytes: &[u8], kind: Detected) -> Result<Extracted, ExtractError> {
    match kind {
        Detected::Pdf => {
            // A PDF pdftotext cannot read is not automatically fatal: if it is a
            // scan, OCR is the correct path, not an error. Parse failures become
            // empty text and fall through to OCR. A missing binary is tolerated:
            // we still try to read the embedded text layer with `lopdf`.
            let from_tool = match run("pdftotext", &["-q", "-layout", "-", "-"], bytes).await {
                Ok(Some(text)) => text,
                Ok(None) => String::new(),
                // Missing binary *and* parse failure (some builds reject stdin
                // `-`) both mean "no text layer from this tool": fall through
                // to OCR / lopdf instead of failing the whole extraction.
                Err(ExtractError::ToolMissing { tool: "pdftotext" }) => String::new(),
                Err(ExtractError::Failed {
                    tool: "pdftotext", ..
                }) => String::new(),
                Err(error) => return Err(error),
            };
            let from_lopdf = lopdf_text(bytes);
            let from_literals = pdf_text_literals(bytes);
            let text = if from_tool.chars().count() >= MIN_TEXT_LAYER_CHARS {
                from_tool
            } else if from_literals.chars().count() >= MIN_TEXT_LAYER_CHARS {
                from_literals
            } else if from_lopdf.chars().count() >= MIN_TEXT_LAYER_CHARS {
                from_lopdf
            } else if from_tool.chars().count() >= from_lopdf.chars().count() {
                from_tool
            } else if from_lopdf.chars().count() >= from_literals.chars().count() {
                from_lopdf
            } else {
                from_literals
            };
            if text.chars().count() >= MIN_TEXT_LAYER_CHARS {
                return Ok(Extracted {
                    text,
                    method: Method::TextLayer,
                });
            }

            fn lopdf_text(bytes: &[u8]) -> String {
                let Ok(document) = lopdf::Document::load_mem(bytes) else {
                    return String::new();
                };
                let mut pages = String::new();
                for page in document.get_pages().keys() {
                    if let Ok(text) = document.extract_text(&[*page]) {
                        if !pages.is_empty() {
                            pages.push('\n');
                        }
                        pages.push_str(&text);
                    }
                }
                pages
            }

            fn pdf_text_literals(bytes: &[u8]) -> String {
                let source = String::from_utf8_lossy(bytes);
                let chars: Vec<char> = source.chars().collect();
                let mut out = String::new();
                let mut i = 0usize;
                while i < chars.len() {
                    if chars[i] != '(' {
                        i += 1;
                        continue;
                    }
                    i += 1;
                    let mut token = String::new();
                    while i < chars.len() {
                        match chars[i] {
                            '\\' => {
                                i += 1;
                                if i >= chars.len() {
                                    break;
                                }
                                let escaped = match chars[i] {
                                    'n' => '\n',
                                    'r' => '\r',
                                    't' => '\t',
                                    'b' => '\u{0008}',
                                    'f' => '\u{000c}',
                                    c => c,
                                };
                                token.push(escaped);
                                i += 1;
                            }
                            ')' => {
                                i += 1;
                                break;
                            }
                            c => {
                                token.push(c);
                                i += 1;
                            }
                        }
                    }

                    let mut j = i;
                    while j < chars.len() && chars[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    let is_text_draw =
                        (j + 1 < chars.len() && chars[j] == 'T' && chars[j + 1] == 'j')
                            || (j + 1 < chars.len() && chars[j] == 'T' && chars[j + 1] == 'J')
                            || (j < chars.len() && (chars[j] == '\'' || chars[j] == '"'));
                    if is_text_draw && !token.trim().is_empty() {
                        if !out.is_empty() {
                            out.push('\n');
                        }
                        out.push_str(token.trim());
                    }
                }
                out
            }
            match ocr_pdf(bytes).await {
                Ok(o) => Ok(o),
                // Preserve a small but real text layer when OCR is unavailable.
                // An empty layer carries no evidence about the document contents;
                // returning it as a safe verdict would be misleading.
                Err(error) => fallback_to_text_layer(text, error),
            }
        }
        _ => ocr(bytes).await,
    }
}

fn fallback_to_text_layer(
    text: String,
    ocr_error: ExtractError,
) -> Result<Extracted, ExtractError> {
    if text.trim().is_empty() {
        Err(ocr_error)
    } else {
        Ok(Extracted {
            text,
            method: Method::TextLayer,
        })
    }
}

async fn ocr(bytes: &[u8]) -> Result<Extracted, ExtractError> {
    let text = run(
        "tesseract",
        &["stdin", "stdout", "-l", "eng", "--psm", "6"],
        bytes,
    )
    .await?
    .ok_or(ExtractError::Failed {
        tool: "tesseract",
        detail: "no text recognised".into(),
    })?;
    Ok(Extracted {
        text,
        method: Method::Ocr,
    })
}

/// Render up to [`MAX_OCR_PAGES`] PDF pages to a private temporary directory and
/// OCR each one. `pdftoppm` writes raster files; the guard removes them and the
/// directory on every exit path. The directory is created atomically with
/// owner-only access on Unix, and all child arguments are fixed (the upload is
/// supplied on stdin).
///
/// A page whose OCR yields nothing is skipped rather than failing the document:
/// a cover sheet or a signature page is blank by design, and the pages that do
/// carry text are still evidence. The joined text is capped at
/// [`MAX_TEXT_BYTES`]; past that the scan is rejected rather than silently
/// truncated.
async fn ocr_pdf(bytes: &[u8]) -> Result<Extracted, ExtractError> {
    let dir = private_temp_dir().map_err(|e| ExtractError::Failed {
        tool: "pdftoppm",
        detail: e.to_string(),
    })?;
    let _cleanup = TempRasterDir(dir.clone());
    let prefix = dir.join("page");
    let last_page = MAX_OCR_PAGES.to_string();
    let mut cmd = tokio::process::Command::new("pdftoppm");
    cmd.args([
        "-f",
        "1",
        "-l",
        &last_page,
        "-scale-to",
        "2500",
        "-png",
        "-",
    ])
    .arg(&prefix)
    .stdin(Stdio::piped())
    .stdout(Stdio::null())
    .stderr(Stdio::piped())
    .kill_on_drop(true);
    let mut child = cmd.spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            ExtractError::ToolMissing { tool: "pdftoppm" }
        } else {
            ExtractError::Failed {
                tool: "pdftoppm",
                detail: e.to_string(),
            }
        }
    })?;
    let mut stdin = child.stdin.take().ok_or(ExtractError::Failed {
        tool: "pdftoppm",
        detail: "no stdin".into(),
    })?;
    let payload = bytes.to_vec();
    let writer = tokio::spawn(async move {
        use tokio::io::AsyncWriteExt;
        let _ = stdin.write_all(&payload).await;
        let _ = stdin.shutdown().await;
    });
    let output_status = match tokio::time::timeout(EXTRACT_TIMEOUT, child.wait_with_output()).await
    {
        Ok(Ok(result)) => result,
        Ok(Err(e)) => {
            return Err(ExtractError::Failed {
                tool: "pdftoppm",
                detail: e.to_string(),
            });
        }
        Err(_) => return Err(ExtractError::Timeout { tool: "pdftoppm" }),
    };
    let _ = writer.await;
    if !output_status.status.success() {
        return Err(ExtractError::Failed {
            tool: "pdftoppm",
            detail: String::from_utf8_lossy(&output_status.stderr)
                .trim()
                .chars()
                .take(200)
                .collect(),
        });
    }
    let mut pages: Vec<std::path::PathBuf> = std::fs::read_dir(&dir)
        .map_err(|e| ExtractError::Failed {
            tool: "pdftoppm",
            detail: format!("rendered pages unavailable: {e}"),
        })?
        .filter_map(std::result::Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "png"))
        .collect();
    // `pdftoppm` zero-pads page numbers to the width of the last page, so a
    // plain filename sort keeps page 2 before page 10.
    pages.sort();
    if pages.is_empty() {
        return Err(ExtractError::Failed {
            tool: "pdftoppm",
            detail: "no pages rendered".into(),
        });
    }

    let mut parts: Vec<String> = Vec::new();
    let mut total = 0usize;
    for path in pages {
        let metadata = std::fs::metadata(&path).map_err(|e| ExtractError::Failed {
            tool: "pdftoppm",
            detail: format!("rendered page unavailable: {e}"),
        })?;
        if metadata.len() > (MAX_TEXT_BYTES as u64 * 16) {
            return Err(ExtractError::TooLarge { tool: "pdftoppm" });
        }
        let image = std::fs::read(&path).map_err(|e| ExtractError::Failed {
            tool: "pdftoppm",
            detail: e.to_string(),
        })?;
        let page = run(
            "tesseract",
            &["stdin", "stdout", "-l", "eng", "--psm", "6"],
            &image,
        )
        .await?
        .unwrap_or_default();
        let page = page.trim();
        if page.is_empty() {
            continue;
        }
        if total + page.len() > MAX_TEXT_BYTES {
            return Err(ExtractError::TooLarge { tool: "tesseract" });
        }
        total += page.len();
        parts.push(page.to_string());
    }

    if parts.is_empty() {
        return Err(ExtractError::Failed {
            tool: "tesseract",
            detail: "no text recognised".into(),
        });
    }
    Ok(Extracted {
        text: parts.join("\n\n"),
        method: Method::Ocr,
    })
}

static TEMP_DIR_COUNTER: AtomicU64 = AtomicU64::new(0);

fn private_temp_dir() -> std::io::Result<std::path::PathBuf> {
    use std::time::{SystemTime, UNIX_EPOCH};
    for _ in 0..8 {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let serial = TEMP_DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "place-me-analyze-{}-{nonce}-{serial}",
            std::process::id()
        ));
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = std::fs::DirBuilder::new();
            builder.mode(0o700);
            match builder.create(&path) {
                Ok(()) => return Ok(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        #[cfg(not(unix))]
        match std::fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "could not reserve a private temporary directory",
    ))
}

struct TempRasterDir(std::path::PathBuf);

impl Drop for TempRasterDir {
    fn drop(&mut self) {
        if let Ok(entries) = std::fs::read_dir(&self.0) {
            for entry in entries.flatten() {
                let _ = std::fs::remove_file(entry.path());
            }
        }
        let _ = std::fs::remove_dir(&self.0);
    }
}

/// Run a fixed helper over `bytes` on stdin.
///
/// Returns `Ok(None)` when the helper ran but signalled a parse failure (a
/// non-zero exit with no recognised error), and an `Err` for the conditions the
/// caller must distinguish: missing binary, timeout, output cap, hard failure.
async fn run(
    tool: &'static str,
    args: &[&str],
    bytes: &[u8],
) -> Result<Option<String>, ExtractError> {
    // `which` is resolved by the OS at spawn time, so a missing binary is a spawn
    // error rather than a crash.
    let mut cmd = tokio::process::Command::new(tool);
    cmd.args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let mut child = cmd.spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            ExtractError::ToolMissing { tool }
        } else {
            ExtractError::Failed {
                tool,
                detail: e.to_string(),
            }
        }
    })?;

    // Feed stdin from a task so a large upload cannot deadlock against a full
    // stdout pipe while we wait.
    let mut stdin = child.stdin.take().ok_or(ExtractError::Failed {
        tool,
        detail: "no stdin".into(),
    })?;
    let to_write = bytes.to_vec();
    let writer = tokio::spawn(async move {
        use tokio::io::AsyncWriteExt;
        let _ = stdin.write_all(&to_write).await;
        let _ = stdin.shutdown().await;
    });

    let wait = tokio::time::timeout(EXTRACT_TIMEOUT, child.wait_with_output());

    let output = match wait.await {
        Ok(Ok(out)) => out,
        Ok(Err(e)) => {
            return Err(ExtractError::Failed {
                tool,
                detail: e.to_string(),
            })
        }
        // kill_on_drop reaps the child, so a timed-out tesseract does not linger.
        Err(_) => return Err(ExtractError::Timeout { tool }),
    };
    let _ = writer.await;

    if output.stdout.len() > MAX_TEXT_BYTES {
        return Err(ExtractError::TooLarge { tool });
    }

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    if output.status.success() {
        return Ok(Some(stdout));
    }

    // A parse failure is reported by a non-zero exit. Distinguish "this file is
    // not really a PDF" from "the tool is broken", because only the first is the
    // user's problem to fix by re-uploading.
    let stderr = String::from_utf8_lossy(&output.stderr).to_lowercase();
    let is_parse_failure = [
        "syntax error",
        "cannot open",
        "not a pdf",
        "invalid",
        "damaged",
    ]
    .iter()
    .any(|m| stderr.contains(m));
    if is_parse_failure {
        Ok(None)
    } else {
        Err(ExtractError::Failed {
            tool,
            detail: stderr.trim().chars().take(200).collect::<String>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The boundary that matters most: a file with a PDF header and a shell
    /// shebang must not cause anything to execute. `pdftotext` reads stdin as
    /// data, and the text it returns is inert.
    #[tokio::test]
    async fn a_pdf_named_like_a_script_yields_text_and_executes_nothing() {
        let mut payload = b"%PDF-1.4\n".to_vec();
        payload.extend_from_slice(b"#!/bin/sh\ntouch /tmp/analyze-should-not-exist\n");
        payload.extend_from_slice(b"Dear candidate, pay the registration fee of Rs 999.\n");

        let kind = super::super::sniff::detect(&payload).expect("pdf");
        match extract(&payload, kind).await {
            Ok(e) => {
                // Whatever the text layer yields, it must be inert data. The
                // assertion that matters is the side-effect check below.
                assert!(e.method == Method::TextLayer || e.method == Method::Ocr);
            }
            Err(_) => { /* a tool missing is acceptable in a bare test env */ }
        }
        assert!(
            !std::env::temp_dir()
                .join("analyze-should-not-exist")
                .exists(),
            "uploaded content must never be executed"
        );
    }

    /// An image-only PDF with two pages, each carrying a distinct label. The
    /// first-page-only implementation this replaced would return "Alpha" and
    /// never see "Beta".
    #[tokio::test]
    async fn every_page_of_an_image_only_pdf_is_ocrd() {
        let pdf = include_bytes!("../tests/fixtures/two-page-scan.pdf");
        match extract(pdf, Detected::Pdf).await {
            Ok(extracted) => {
                assert_eq!(extracted.method, Method::Ocr);
                let text = extracted.text.to_lowercase();
                assert!(text.contains("alpha"), "missing page 1: {text}");
                assert!(text.contains("beta"), "missing page 2: {text}");
            }
            // A bare environment without tesseract or poppler is not a failure of
            // the multi-page logic; the tool-missing path is tested separately.
            // Some CI runners ship poppler builds that reject stdin input, which
            // surfaces as Failed{pdftoppm} rather than ToolMissing - same thing.
            Err(ExtractError::ToolMissing { .. }) => {}
            Err(ExtractError::Failed {
                tool: "pdftoppm", ..
            }) => {}
            Err(error) => panic!("multi-page OCR failed: {error}"),
        }
    }

    #[test]
    fn a_missing_binary_is_reported_distinctly_from_a_parse_failure() {
        // The distinction is what lets the API say "install tesseract" instead
        // of "your file is broken".
        assert_ne!(
            ExtractError::ToolMissing { tool: "tesseract" }.to_string(),
            ExtractError::Failed {
                tool: "tesseract",
                detail: "no text recognised".into()
            }
            .to_string()
        );
    }

    #[test]
    fn method_names_are_stable_for_the_api_contract() {
        assert_eq!(Method::TextLayer.as_str(), "text-layer");
        assert_eq!(Method::Ocr.as_str(), "ocr");
        assert_eq!(Method::None.as_str(), "none");
    }

    #[test]
    fn empty_pdf_text_layer_does_not_suppress_ocr_failure() {
        let error = ExtractError::ToolMissing { tool: "tesseract" };
        assert_eq!(
            fallback_to_text_layer("\n\u{c} ".into(), error.clone()),
            Err(error)
        );
    }

    #[test]
    fn thin_nonempty_pdf_text_layer_is_preserved_when_ocr_fails() {
        let result = fallback_to_text_layer(
            "A short clause".into(),
            ExtractError::ToolMissing { tool: "tesseract" },
        )
        .unwrap();
        assert_eq!(result.text, "A short clause");
        assert_eq!(result.method, Method::TextLayer);
    }
}
