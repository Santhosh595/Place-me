//! Offer-letter analysis: upload a PDF or image, get a trust verdict.
//!
//! This crate deliberately contains no HTTP types, no database handles, and no
//! persistence. Its whole job is the part that is hard to get right and easy to
//! get dangerously wrong: taking bytes from an untrusted source, deciding what
//! they are, extracting text without executing them, and handing the result to
//! the same deterministic trust engine that scores a forwarded message.
//!
//! # What is stored, and what is not
//!
//! Nothing. Extracted text is passed in memory to [`analyze_bytes`] and returned
//! as part of the verdict response. There is no `INSERT` in this crate, no
//! quarantine write, and no temp file that outlives a call. PDFs are rasterized
//! in a private temporary directory which is removed before the call returns. A user who wants a
//! scanned letter kept says so explicitly through the normal opportunity path,
//! which stores the same data the user chose to keep -- not the upload itself.
//!
//! The one thing worth naming: the verdict is not persisted either, so re-running
//! the same letter re-runs the analysis. That is the correct trade for a scanner
//! whose input is personal documents, and it means a compromised database cannot
//! be mined for other people's offer letters.

// `deny`, not `forbid`: the egress tests below must mutate process env
// (unsafe on Rust 2024) under ENV_LOCK, which needs one narrow allowance.
// Everywhere else unsafe remains a hard error, and `-D warnings` in CI
// keeps it that way.
#![deny(unsafe_code)]

pub mod extract;
pub mod sniff;

use std::time::Duration;

pub use extract::{ExtractError, Extracted, Method};
pub use sniff::{Detected, Rejection};

use place_me_trust::{
    AnalyzeRequest, AnalyzeResponse, DomainCache, Reason, ReputationProviders, Verdict,
};

/// Default upload cap: 10 MB.
///
/// An offer letter is a page or two; the largest realistic scan of one is a
/// couple of megabytes. Ten leaves generous room for a multi-page PDF with
/// images while keeping the worst case (a decompression bomb) cheap to refuse.
pub const DEFAULT_MAX_BYTES: u64 = 10 * 1024 * 1024;

/// The verdict plus the facts a caller needs to present it honestly.
#[derive(Debug, Clone)]
pub struct Analysis {
    pub detected: Detected,
    pub method: Method,
    /// The extracted text. Returned so the user can see what was actually read --
    /// and so a "safe" verdict on a mis-scanned page can be checked.
    pub text: String,
    /// True when extraction produced too little text to analyse meaningfully.
    /// A clean rules result becomes `cautious` when this flag is true, so a
    /// document from which almost nothing was read is never shown as safe.
    pub low_confidence: bool,
    pub verdict: AnalyzeResponse,
}

/// Below this many characters, a verdict is marked low confidence.
const LOW_CONFIDENCE_CHARS: usize = 40;

/// Admission and extraction policy, supplied by the caller.
///
/// Configured rather than hard-coded so the limits are visible at the route that
/// enforces them, and testable without touching a global.
#[derive(Clone)]
pub struct Analyzer {
    pub max_bytes: u64,
    pub llm: Option<place_me_trust::LlmConfig>,
    pub http: reqwest::Client,
}

/// Hand-written because `LlmConfig` holds an API key, and a derived `Debug`
/// would print it into any log line that formats this struct.
impl std::fmt::Debug for Analyzer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Analyzer")
            .field("max_bytes", &self.max_bytes)
            .field(
                "llm",
                &if self.llm.is_some() {
                    "configured"
                } else {
                    "absent"
                },
            )
            .finish()
    }
}

impl Analyzer {
    /// Build the server-side analyzer.
    ///
    /// The LLM layer is off unless the operator both configured a provider and
    /// set `PLACE_ME_LLM_CONSENT=1`. A key alone is not consent: the offer text
    /// is the reader's data, and an env var can be inherited from a shell or a
    /// deployment template without the reader ever agreeing to send it.
    pub fn from_env() -> Self {
        let consented = matches!(
            std::env::var("PLACE_ME_LLM_CONSENT").as_deref(),
            Ok("1" | "true" | "yes")
        );
        Self {
            llm: if consented {
                place_me_trust::LlmConfig::from_env()
            } else {
                None
            },
            ..Self::default()
        }
    }
}

impl Default for Analyzer {
    fn default() -> Self {
        Self {
            max_bytes: DEFAULT_MAX_BYTES,
            // Rules only. `from_env` is the only path that may add the LLM.
            llm: None,
            http: reqwest::Client::builder()
                .timeout(Duration::from_secs(20))
                .connect_timeout(Duration::from_secs(10))
                .user_agent(concat!("place-me/", env!("CARGO_PKG_VERSION")))
                .build()
                // A client that cannot be built would panic at startup; degrade to
                // rules-only rather than taking the server down.
                .unwrap_or_default(),
        }
    }
}

impl Analyzer {
    /// Reject, extract, and analyse an upload.
    ///
    /// `message` carries optional caller context -- a filename is deliberately
    /// *not* included, because it is attacker-controlled and would let a name
    /// alone influence the verdict.
    pub async fn analyze_bytes(
        &self,
        bytes: &[u8],
        url: Option<String>,
        company: Option<String>,
        cache: &DomainCache,
        rep: &ReputationProviders,
    ) -> Result<Analysis, Rejection> {
        // 1. Admit on content, bounded by size. Nothing downstream sees bytes
        //    that are too large or not on the allowlist.
        let detected = sniff::admit(bytes, self.max_bytes)?;

        // 2. Extract. A parse failure is not a rejection: the upload *was*
        //    legitimate, we simply could not read it. Both are surfaced, but they
        //    are different failures and the caller reports them differently.
        let Extracted { text, method } = extract::extract(bytes, detected)
            .await
            .map_err(|e| Rejection::Unreadable(e.to_string()))?;

        let low_confidence = text.trim().chars().count() < LOW_CONFIDENCE_CHARS;

        // 3. The same rules and the same LLM layer that score a forwarded
        //    message. One engine, so a letter and a text message cannot disagree
        //    about the same suspicious phrase.
        let req = AnalyzeRequest {
            message: text.clone(),
            url,
            sender_email: None,
            company,
            known_companies: Vec::new(),
            ..AnalyzeRequest::default()
        };
        let rules = place_me_trust::analyze(&req, cache, rep).await;

        let mut verdict =
            match place_me_trust::llm::explain(self.llm.as_ref(), &self.http, &text, "", &rules)
                .await
            {
                Ok(Some(a)) => {
                    // The hard-rule floors in `reconcile` already prevent the model
                    // from softening a scam verdict, so its adjusted score is applied
                    // as-is rather than being second-guessed here.
                    let mut v = rules.clone();
                    v.score = a.score;
                    v.verdict = a.verdict;
                    v.explanation = a.explanation;
                    v
                }
                // No key, or the model failed: the deterministic answer stands.
                Ok(None) | Err(_) => rules,
            };

        apply_low_confidence_notice(&mut verdict, low_confidence);

        Ok(Analysis {
            detected,
            method,
            text,
            low_confidence,
            verdict,
        })
    }
}

fn apply_low_confidence_notice(verdict: &mut AnalyzeResponse, low_confidence: bool) {
    if !low_confidence {
        return;
    }
    let detail = "Too little readable text was extracted to assess this offer reliably.";
    if verdict.verdict == Verdict::Safe {
        verdict.verdict = Verdict::Cautious;
        verdict.explanation = format!("Worth checking. {detail}");
    }
    verdict
        .reasons
        .push(Reason::new("low_confidence_extraction", 0, detail));
}

#[cfg(test)]
mod low_confidence_tests {
    use super::*;

    fn clean_result() -> AnalyzeResponse {
        AnalyzeResponse {
            verdict: Verdict::Safe,
            score: 0,
            reasons: Vec::new(),
            explanation: "No scam indicators found.".into(),
            checked_at: String::new(),
            domain: None,
            domain_incomplete: false,
            rule_pack: place_me_trust::types::RulePackInfo {
                version: place_me_trust::config::rule_pack::VERSION.to_string(),
                updated: place_me_trust::config::rule_pack::UPDATED.to_string(),
                rules: 9,
            },
        }
    }

    #[test]
    fn blank_and_garbage_ocr_never_look_safe() {
        for extracted in ["", "x#?%{}[]_~!@#$%^&*()+=\\\\|||:::??"] {
            let low_confidence = extracted.trim().chars().count() < LOW_CONFIDENCE_CHARS;
            assert!(low_confidence);
            let mut result = clean_result();
            apply_low_confidence_notice(&mut result, low_confidence);
            assert_eq!(result.verdict, Verdict::Cautious, "{extracted:?}");
            assert!(result
                .reasons
                .iter()
                .any(|r| r.code == "low_confidence_extraction" && r.weight == 0));
        }
    }

    #[test]
    fn confident_safe_result_stays_safe() {
        let mut result = clean_result();
        apply_low_confidence_notice(&mut result, false);
        assert_eq!(result.verdict, Verdict::Safe);
        assert!(result.reasons.is_empty());
    }
}

#[cfg(test)]
#[allow(unsafe_code)] // env mutation in tests only; serialised by ENV_LOCK below
mod egress_tests {
    use super::*;
    use std::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    fn set(key: &str, value: &str) {
        // SAFETY: the lock serialises every mutation in this test binary.
        unsafe { std::env::set_var(key, value) };
    }

    #[test]
    fn the_default_analyzer_never_calls_a_model() {
        assert!(Analyzer::default().llm.is_none());
    }

    #[test]
    fn a_key_alone_does_not_consent_to_sending_offer_text() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set("PLACE_ME_LLM_API_KEY", "sk-test");
        set("PLACE_ME_LLM_BASE_URL", "http://127.0.0.1:9999/v1");
        set("PLACE_ME_LLM_MODEL", "test-model");
        // SAFETY: guarded by ENV_LOCK.
        unsafe { std::env::remove_var("PLACE_ME_LLM_CONSENT") };
        assert!(
            Analyzer::from_env().llm.is_none(),
            "a key without consent must leave the model off"
        );

        set("PLACE_ME_LLM_CONSENT", "1");
        assert!(
            Analyzer::from_env().llm.is_some(),
            "explicit consent plus a key enables it"
        );

        unsafe {
            std::env::remove_var("PLACE_ME_LLM_CONSENT");
            std::env::remove_var("PLACE_ME_LLM_API_KEY");
            std::env::remove_var("PLACE_ME_LLM_BASE_URL");
            std::env::remove_var("PLACE_ME_LLM_MODEL");
        }
    }
}
