//! The two agents: provider configuration, and the context that is sent to a
//! model.
//!
//! This module holds only what can be decided without I/O: which providers the
//! picker offers, whether a configuration is usable, how a run's state machine
//! is spelled, and how secrets are stripped from text on its way to storage or a
//! log. The HTTP call lives in `career-os-agent`; the rows live in
//! `career-os-db`; the routes live in `career-os-api`.
//!
//! The split is not ceremony. Provider validation has to agree between the
//! create route and the update route, a test for "a key never appears in an
//! error" needs no database or socket, and the model-facing prompt and context
//! builders must be exercisable without a provider being configured at all.

pub mod copilot;
pub mod doctor;
pub mod memory;
pub mod presets;
pub mod privacy;
pub mod tools;
pub mod types;

pub use copilot::{
    extract_json, validate_output, CopilotContext, CopilotGoal, CopilotInput, CopilotKind,
    CopilotMilestone, CopilotOpportunity, CopilotPeriod, CopilotProfile, CopilotResume,
    CopilotSkill, MAX_RESUME_CHARS,
};
pub use doctor::{
    parse_log_line, system_prompt, ActionInput, ActionOutcome, ChatInput, ChatTurn, DoctorAction,
    DoctorJob, DoctorReport, DoctorSource, LogLevel, LogQuery, LogTail,
};
pub use memory::{
    prompt_section as memory_prompt_section, AgentMemory, MemoryKind, MAX_MEMORY_BRIEF,
    MAX_MEMORY_CHARS,
};
pub use presets::{preset, ProviderPreset, PRESETS};
pub use types::{
    key_hint, redact, AgentKind, AgentMessage, AgentRun, AgentSettings, AgentSettingsInput,
    AgentUsage, Provider, ProviderConfig, ProviderInput, ProviderPatch, ProviderSecret, RunStatus,
    DEFAULT_DAILY_CALL_CAP, DEFAULT_TIMEOUT_SECS,
};
