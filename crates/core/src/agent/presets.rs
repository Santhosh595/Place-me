//! The provider picker's presets.
//!
//! A preset is a *starting point*, not an integration. It carries the one thing
//! that is painful to type and easy to get wrong -- the base URL of an
//! OpenAI-compatible endpoint -- plus a label for the picker. Everything else
//! (the key, the model, even the base URL) stays editable, because a preset
//! that cannot be corrected is a preset that is wrong six months from now.
//!
//! Every endpoint here speaks the OpenAI `/chat/completions` shape. That is the
//! real constraint on membership: a provider whose API is not wire-compatible
//! would need its own client, and pretending otherwise would produce a picker
//! entry that fails on the first call.
//!
//! The default models are *suggestions*, not pins. They exist so the form can be
//! submitted with one click, and `GET /agent/providers/{id}/models` replaces
//! them with what the provider actually serves. A free tier that renames a model
//! is a normal event, not a bug in this table.

use serde::{Deserialize, Serialize};

/// One preset entry, as sent to the Settings picker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProviderPreset {
    /// Stable id, stored on the provider row so the family is still visible
    /// after the base URL is edited.
    pub id: &'static str,
    /// What the picker shows.
    pub label: &'static str,
    pub base_url: &'static str,
    /// True when the endpoint is expected to be on this machine. Drives the
    /// consent gate and the "key can be blank" hint; not a security boundary on
    /// its own, which is why the request builder still sends no key rather than
    /// an empty one.
    pub is_local: bool,
    /// A model name likely to exist. Fetched models win when the provider lists
    /// them.
    pub default_model: &'static str,
    /// One line of context for the picker: free tier, or where to get a key.
    pub note: &'static str,
}

/// The presets, in picker order: hosted free tiers first, then local servers,
/// then the escape hatch.
pub const PRESETS: &[ProviderPreset] = &[
    ProviderPreset {
        id: "omniroute",
        label: "OmniRoute gateway",
        // A gateway is wherever the reader runs it. There is no honest default
        // host, so the field starts empty and must be typed.
        base_url: "",
        is_local: false,
        default_model: "",
        note: "Your own OpenAI-compatible gateway. Enter its URL and model.",
    },
    ProviderPreset {
        id: "groq",
        label: "Groq",
        base_url: "https://api.groq.com/openai/v1",
        is_local: false,
        default_model: "llama-3.3-70b-versatile",
        note: "Free tier, very fast. Key from console.groq.com.",
    },
    ProviderPreset {
        id: "gemini",
        label: "Google Gemini",
        base_url: "https://generativelanguage.googleapis.com/v1beta/openai",
        is_local: false,
        default_model: "gemini-2.0-flash",
        note: "Free tier via Google AI Studio. OpenAI-compatible path.",
    },
    ProviderPreset {
        id: "openrouter",
        label: "OpenRouter",
        base_url: "https://openrouter.ai/api/v1",
        is_local: false,
        default_model: "meta-llama/llama-3.3-70b-instruct:free",
        note: "One key, many models; `:free` models cost nothing.",
    },
    ProviderPreset {
        id: "cerebras",
        label: "Cerebras",
        base_url: "https://api.cerebras.ai/v1",
        is_local: false,
        default_model: "llama3.1-8b",
        note: "Free tier. Key from cloud.cerebras.ai.",
    },
    ProviderPreset {
        id: "mistral",
        label: "Mistral",
        base_url: "https://api.mistral.ai/v1",
        is_local: false,
        default_model: "mistral-small-latest",
        note: "Free experiment tier. Key from console.mistral.ai.",
    },
    ProviderPreset {
        id: "together",
        label: "Together AI",
        base_url: "https://api.together.xyz/v1",
        is_local: false,
        default_model: "meta-llama/Llama-3.3-70B-Instruct-Turbo-Free",
        note: "Free models are marked `-Free` in the id.",
    },
    ProviderPreset {
        id: "huggingface",
        label: "Hugging Face",
        base_url: "https://router.huggingface.co/v1",
        is_local: false,
        default_model: "meta-llama/Llama-3.1-8B-Instruct",
        note: "Inference router; free credits. Key from huggingface.co.",
    },
    ProviderPreset {
        id: "github",
        label: "GitHub Models",
        base_url: "https://models.inference.ai.azure.com",
        is_local: false,
        default_model: "gpt-4o-mini",
        note: "Free with a GitHub token that has models:read.",
    },
    ProviderPreset {
        id: "ollama",
        label: "Ollama (local)",
        base_url: "http://127.0.0.1:11434/v1",
        is_local: true,
        default_model: "llama3.2",
        note: "Runs on this machine. No key needed. `ollama serve`.",
    },
    ProviderPreset {
        id: "lmstudio",
        label: "LM Studio (local)",
        base_url: "http://127.0.0.1:1234/v1",
        is_local: true,
        default_model: "local-model",
        note: "Start the local server in LM Studio. No key needed.",
    },
    ProviderPreset {
        id: "llamacpp",
        label: "llama.cpp (local)",
        base_url: "http://127.0.0.1:8080/v1",
        is_local: true,
        default_model: "local-model",
        note: "`llama-server` exposes an OpenAI-compatible API.",
    },
    ProviderPreset {
        id: "vllm",
        label: "vLLM (local)",
        base_url: "http://127.0.0.1:8000/v1",
        is_local: true,
        default_model: "local-model",
        note: "vLLM's OpenAI-compatible server.",
    },
    ProviderPreset {
        id: "custom",
        label: "Custom (OpenAI-compatible)",
        base_url: "",
        is_local: false,
        default_model: "",
        note: "Any endpoint that speaks OpenAI /chat/completions.",
    },
];

/// The preset with this id, if any.
pub fn preset(id: &str) -> Option<&'static ProviderPreset> {
    PRESETS.iter().find(|p| p.id == id)
}

/// True when `id` is one of the known preset ids.
pub fn is_known_preset(id: &str) -> bool {
    preset(id).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_preset_has_a_unique_id_and_a_usable_url() {
        let mut seen = std::collections::BTreeSet::new();
        for p in PRESETS {
            assert!(seen.insert(p.id), "duplicate preset id {}", p.id);
            if p.id == "custom" || p.id == "omniroute" {
                // These have no honest default URL: the reader supplies it.
                continue;
            }
            assert!(
                p.base_url.starts_with("http://") || p.base_url.starts_with("https://"),
                "{} has a base URL that is not http(s): {}",
                p.id,
                p.base_url
            );
            assert!(
                !p.default_model.is_empty() || p.id == "omniroute",
                "{} has no default model",
                p.id
            );
        }
    }

    #[test]
    fn every_local_preset_is_on_loopback() {
        for p in PRESETS.iter().filter(|p| p.is_local) {
            assert!(
                p.base_url.contains("127.0.0.1") || p.base_url.contains("localhost"),
                "{} is marked local but points at {}",
                p.id,
                p.base_url
            );
        }
    }

    #[test]
    fn hosted_presets_are_not_marked_local() {
        for p in PRESETS.iter().filter(|p| !p.is_local) {
            assert!(
                !p.base_url.contains("127.0.0.1"),
                "{} is marked hosted but points at loopback",
                p.id
            );
        }
    }
}
