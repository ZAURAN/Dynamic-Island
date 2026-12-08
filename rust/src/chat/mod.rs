//! The chat engine (C# `Core/Chat`, `ChatRunner`, `CliLocator`, `HotkeyChoices`): what a CLI run reports, the
//! stream parsers, the conversation, the input field model, the runner and the hotkey choices. No UI here.

pub mod hotkey;
pub mod input;
pub mod parsers;
pub mod runner;
pub mod session;

pub use crate::app::settings::ChatProvider;

/// What a CLI run reports, line by line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatEvent {
    SessionStarted(String),
    /// Append.
    TextDelta(String),
    /// The whole text so far (when the CLI sends whole messages).
    TextReplace(String),
    Completed(Option<String>),
    /// Russian, user-facing.
    Failed(String),
}

/// «Claude Code» / «Codex».
pub fn provider_name(p: ChatProvider) -> &'static str {
    match p {
        ChatProvider::Claude => "Claude Code",
        ChatProvider::Codex => "Codex",
    }
}
