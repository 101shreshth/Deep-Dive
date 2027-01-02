mod shapes;
mod bot;
#[cfg(target_os = "linux")]
mod linux_board;
#[cfg(target_os = "linux")]
mod linux_blocks;
#[cfg(target_os = "linux")]
mod linux_gameplay;
mod search;
mod agenda;
mod route_watch;
mod local;
#[cfg(target_os = "linux")]
mod jev_navigation;
#[cfg(test)]
mod dive4_tests;
pub mod arena;
mod consent;
pub mod controller;
pub mod draft_stream;
pub mod executor;
pub mod fixture;
pub mod gate;
pub mod harness;
pub mod lens_flow;
pub mod loop_time;
mod effort;
mod point;
pub mod model_profile;
pub mod numbers;
pub mod observer;
pub mod plan_guard;
pub mod prepare;
pub mod prompt;
pub mod reflex_guard;
pub mod sandbox;
pub mod settle;
pub mod stream_shadow;
pub mod task_record;
pub mod thought_spec;
pub mod tictactoe;
pub mod verify;

pub use arena::{run_dive_arena, ArenaReport, ArenaScenarioOutcome};
pub use executor::{ExecutedAction, ToolExecutor};
pub use agenda::PausedTaskStatus;
pub use harness::{AgentHarness, AgentRunOutcome, LiveStatus, SessionTurn};
pub use prompt::system_prompt;
pub use sandbox::{
    run_sandbox_deterministic_tests, run_sandbox_window_process, run_test_case, SandboxHandle,
    TestCaseResult, TestMode,
};
pub use task_record::TaskRecord;

mod session_chain;
mod session_recall;

/// One worker for all tests here: starting two at the same moment can fail.
#[cfg(test)]
pub(crate) fn test_uia() -> buadive_uia::UiaEngine {
    static UIA: std::sync::OnceLock<buadive_uia::UiaEngine> = std::sync::OnceLock::new();
    UIA.get_or_init(|| buadive_uia::UiaEngine::start().expect("UiaEngine::start")).clone()
}
