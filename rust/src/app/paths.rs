//! All on-disk locations, as the C# `AppPaths`. A sandboxed run (`--data-dir`, `--demo`) keeps everything under the data dir.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct AppPaths {
    pub sandboxed: bool,
    /// `%APPDATA%\DynamicIsland` or `--data-dir` (absolute).
    pub data_dir: PathBuf,
    /// `%LOCALAPPDATA%\DynamicIsland` or `<data-dir>\local`.
    pub local_dir: PathBuf,
    pub logs_dir: PathBuf,
    pub chat_workspace: PathBuf,
    pub settings_file: PathBuf,
    pub shelf_file: PathBuf,
    /// `--claude-settings` or `%USERPROFILE%\.claude\settings.json`.
    pub claude_settings: PathBuf,
    /// `--codex-home`, else `CODEX_HOME`, else `%USERPROFILE%\.codex`.
    pub codex_home: PathBuf,
}

fn absolute(p: &Path) -> PathBuf {
    std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf())
}

impl AppPaths {
    pub fn new(data_dir: Option<&Path>, claude_settings: Option<&Path>, codex_home: Option<&Path>) -> Self {
        Self::with_env(data_dir, claude_settings, codex_home, |name| std::env::var(name).ok())
    }

    /// Same, with the environment injected (tests).
    pub fn with_env(data_dir: Option<&Path>, claude_settings: Option<&Path>, codex_home: Option<&Path>, env: impl Fn(&str) -> Option<String>) -> Self {
        let var = |name: &str| PathBuf::from(env(name).unwrap_or_default());
        let sandboxed = data_dir.is_some();
        let data = data_dir.map_or_else(|| var("APPDATA").join("DynamicIsland"), absolute);
        let local = if sandboxed { data.join("local") } else { var("LOCALAPPDATA").join("DynamicIsland") };
        let home = var("USERPROFILE");
        let codex_env = env("CODEX_HOME").filter(|v| !v.trim().is_empty());
        Self {
            sandboxed,
            logs_dir: local.join("logs"),
            chat_workspace: local.join("chat-workspace"),
            settings_file: data.join("settings.json"),
            shelf_file: data.join("shelf.json"),
            claude_settings: claude_settings.map_or_else(|| home.join(".claude").join("settings.json"), absolute),
            codex_home: codex_home.map(absolute).or(codex_env.map(PathBuf::from)).unwrap_or_else(|| home.join(".codex")),
            data_dir: data,
            local_dir: local,
        }
    }

    pub fn ensure_created(&self) -> std::io::Result<()> {
        for dir in [&self.data_dir, &self.local_dir, &self.logs_dir] {
            std::fs::create_dir_all(dir)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(name: &str) -> Option<String> {
        match name {
            "APPDATA" => Some("C:\\U\\AppData\\Roaming".into()),
            "LOCALAPPDATA" => Some("C:\\U\\AppData\\Local".into()),
            "USERPROFILE" => Some("C:\\U".into()),
            "CODEX_HOME" => Some("  ".into()),
            _ => None,
        }
    }

    #[test]
    fn real_run_uses_appdata_localappdata_and_the_profile() {
        let p = AppPaths::with_env(None, None, None, env);
        assert!(!p.sandboxed);
        assert_eq!(p.settings_file, Path::new("C:\\U\\AppData\\Roaming\\DynamicIsland\\settings.json"));
        assert_eq!(p.logs_dir, Path::new("C:\\U\\AppData\\Local\\DynamicIsland\\logs"));
        assert_eq!(p.chat_workspace, Path::new("C:\\U\\AppData\\Local\\DynamicIsland\\chat-workspace"));
        assert_eq!(p.claude_settings, Path::new("C:\\U\\.claude\\settings.json"));
        assert_eq!(p.codex_home, Path::new("C:\\U\\.codex"), "a blank CODEX_HOME is ignored");
        let with_env = AppPaths::with_env(None, None, None, |n| if n == "CODEX_HOME" { Some("D:\\cx".into()) } else { env(n) });
        assert_eq!(with_env.codex_home, Path::new("D:\\cx"));
    }

    #[test]
    fn sandbox_keeps_everything_under_the_data_dir() {
        let p = AppPaths::with_env(Some(Path::new("E:\\sb\\data")), Some(Path::new("E:\\sb\\c.json")), Some(Path::new("E:\\sb\\codex")), env);
        assert!(p.sandboxed);
        assert_eq!(p.local_dir, Path::new("E:\\sb\\data\\local"));
        assert_eq!(p.logs_dir, Path::new("E:\\sb\\data\\local\\logs"));
        assert_eq!(p.shelf_file, Path::new("E:\\sb\\data\\shelf.json"));
        assert_eq!((p.claude_settings.as_path(), p.codex_home.as_path()), (Path::new("E:\\sb\\c.json"), Path::new("E:\\sb\\codex")));
    }
}
