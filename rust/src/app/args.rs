//! Command line, as the C# `AppArgs`: case-insensitive flags, unknown ones ignored (and logged).

use std::path::PathBuf;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AppArgs {
    /// `--demo [scene]`, `idle` when the scene is missing.
    pub demo: Option<String>,
    pub data_dir: Option<PathBuf>,
    /// `--port 1..65535`; anything else is ignored.
    pub port: Option<u16>,
    pub claude_settings: Option<PathBuf>,
    pub codex_home: Option<PathBuf>,
    pub connect_claude: bool,
    pub connect_codex: bool,
    pub disconnect_all: bool,
    /// `--settings`: open the settings window after start.
    pub open_settings: bool,
    /// `--autostart`: launched by the Run key.
    pub autostart: bool,
    /// `--shot <file> <scene>`: render a scene off screen and exit (debug).
    pub shot: Option<(PathBuf, String)>,
    /// `--media-dump`: print what the media session reads and exit (debug).
    pub media_dump: bool,
    /// `--wait-pid <pid>`: wait for that process to end first (restart).
    pub wait_pid: Option<u32>,
    pub unknown: Vec<String>,
}

impl AppArgs {
    pub fn parse(args: &[String]) -> Self {
        let mut a = AppArgs::default();
        let mut it = args.iter();
        while let Some(arg) = it.next() {
            match arg.to_lowercase().as_str() {
                "--demo" => a.demo = Some(it.next().cloned().unwrap_or_else(|| "idle".into())),
                "--data-dir" => a.data_dir = it.next().map(PathBuf::from),
                "--port" => a.port = it.next().and_then(|p| p.parse().ok()).filter(|p| *p > 0),
                "--claude-settings" => a.claude_settings = it.next().map(PathBuf::from),
                "--codex-home" => a.codex_home = it.next().map(PathBuf::from),
                "--connect-claude" => a.connect_claude = true,
                "--connect-codex" => a.connect_codex = true,
                "--disconnect-all" => a.disconnect_all = true,
                "--settings" => a.open_settings = true,
                "--autostart" => a.autostart = true,
                "--shot" => a.shot = it.next().zip(it.next()).map(|(file, scene)| (PathBuf::from(file), scene.clone())),
                "--media-dump" => a.media_dump = true,
                "--wait-pid" => a.wait_pid = it.next().and_then(|p| p.parse().ok()),
                _ => a.unknown.push(arg.clone()),
            }
        }
        a
    }

    /// `--demo` or `--data-dir`: never touches the Run key or the real agent configs.
    pub fn is_sandboxed(&self) -> bool {
        self.demo.is_some() || self.data_dir.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(a: &[&str]) -> AppArgs {
        AppArgs::parse(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn flags_are_case_insensitive_and_unknown_ones_are_kept_aside() {
        let a = parse(&["--Data-Dir", "D:\\x", "--CONNECT-CLAUDE", "--whatever", "--settings", "--autostart", "--codex-home", "C:\\c", "--claude-settings", "C:\\s.json"]);
        assert_eq!(a.data_dir, Some(PathBuf::from("D:\\x")));
        assert!(a.connect_claude && a.open_settings && a.autostart && !a.connect_codex && !a.disconnect_all);
        assert_eq!(a.codex_home, Some(PathBuf::from("C:\\c")));
        assert_eq!(a.claude_settings, Some(PathBuf::from("C:\\s.json")));
        assert_eq!(a.unknown, ["--whatever"]);
        assert!(a.is_sandboxed());
        assert!(!parse(&[]).is_sandboxed());
    }

    #[test]
    fn port_must_be_1_to_65535() {
        assert_eq!(parse(&["--port", "47901"]).port, Some(47901));
        assert_eq!(parse(&["--port", "0"]).port, None);
        assert_eq!(parse(&["--port", "65536"]).port, None);
        assert_eq!(parse(&["--port", "abc", "--disconnect-all"]).port, None);
        assert!(parse(&["--port", "abc", "--disconnect-all"]).disconnect_all);
        assert_eq!(parse(&["--port"]).port, None);
    }

    #[test]
    fn demo_defaults_to_idle_and_debug_flags_parse() {
        assert_eq!(parse(&["--demo"]).demo.as_deref(), Some("idle"));
        assert_eq!(parse(&["--demo", "media"]).demo.as_deref(), Some("media"));
        assert!(parse(&["--demo"]).is_sandboxed());
        assert_eq!(parse(&["--shot", "a.png", "agents"]).shot, Some((PathBuf::from("a.png"), "agents".into())));
        assert_eq!(parse(&["--shot", "a.png"]).shot, None);
        assert!(parse(&["--media-dump"]).media_dump);
        assert_eq!(parse(&["--wait-pid", "42"]).wait_pid, Some(42));
    }
}
