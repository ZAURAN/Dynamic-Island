//! Pure island logic, ported from the C# `Core/Island`: no Win32, no drawing, time injected where it matters.

pub mod dots;
pub mod hub;
pub mod layout;
pub mod motion;
pub mod peek;
pub mod presenter;
pub mod shape;

/// What the island can show; one per feature. Same order as the C# `ActivityKind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Media,
    Agents,
    Timer,
    Chat,
    Volume,
    Battery,
    Keyboard,
    Privacy,
    Onboarding,
    Downloads,
    // not in C#
    Network,
    Headphones,
    Brightness,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IslandMode {
    Hidden,
    Idle,
    Compact,
    Peek,
    Expanded,
}

/// Compact presence priorities (C# `Priorities`).
pub mod priority {
    pub const AGENT_PERMISSION: i32 = 100;
    pub const TIMER_FINISHED: i32 = 90;
    pub const VOLUME: i32 = 80;
    pub const AGENT_WORKING: i32 = 70;
    pub const MEDIA_PLAYING: i32 = 60;
    pub const TIMER_RUNNING: i32 = 50;
    pub const AGENT_DONE: i32 = 40;
    pub const MEDIA_PAUSED: i32 = 20;
    pub const NONE: i32 = 0;
}
