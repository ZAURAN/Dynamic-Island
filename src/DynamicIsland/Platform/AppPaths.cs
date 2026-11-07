using System.IO;

namespace DynamicIsland.Platform;

/// <summary>All on-disk locations. Sandboxed (<c>--demo</c> / <c>--data-dir</c>) runs keep everything under the data dir.</summary>
public sealed class AppPaths
{
    public AppPaths(string? dataDirOverride, string? claudeSettingsOverride = null, string? codexHomeOverride = null)
    {
        IsSandboxed = dataDirOverride != null;
        DataDir = dataDirOverride != null
            ? Path.GetFullPath(dataDirOverride)
            : Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "DynamicIsland");
        LocalDir = IsSandboxed
            ? Path.Combine(DataDir, "local")
            : Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "DynamicIsland");
        LogsDir = Path.Combine(LocalDir, "logs");
        ChatWorkspace = Path.Combine(LocalDir, "chat-workspace");

        var home = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
        ClaudeSettingsPath = claudeSettingsOverride != null
            ? Path.GetFullPath(claudeSettingsOverride)
            : Path.Combine(home, ".claude", "settings.json");
        var codexEnv = Environment.GetEnvironmentVariable("CODEX_HOME");
        CodexHome = codexHomeOverride != null
            ? Path.GetFullPath(codexHomeOverride)
            : !string.IsNullOrWhiteSpace(codexEnv) ? codexEnv : Path.Combine(home, ".codex");
    }

    public bool IsSandboxed { get; }
    public string DataDir { get; }
    public string LocalDir { get; }
    public string LogsDir { get; }
    public string ChatWorkspace { get; }
    public string ClaudeSettingsPath { get; }
    public string CodexHome { get; }
    public string SettingsFile => Path.Combine(DataDir, "settings.json");

    public void EnsureCreated()
    {
        Directory.CreateDirectory(DataDir);
        Directory.CreateDirectory(LocalDir);
        Directory.CreateDirectory(LogsDir);
    }
}
