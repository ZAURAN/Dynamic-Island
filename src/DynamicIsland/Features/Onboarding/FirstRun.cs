using DynamicIsland.Core.Settings;
using DynamicIsland.Platform;

namespace DynamicIsland.Features.Onboarding;

public sealed record FirstRunResult(bool Ran, bool ClaudeFound, bool CodexFound);

/// <summary>First start in a normal or sandboxed run: autostart on, <c>FirstRunDone</c> set, which agent CLIs exist.</summary>
public static class FirstRun
{
    /// <summary>
    /// Already done → <c>Ran = false</c>, nothing changes. Otherwise turns <c>Autostart</c> on (through
    /// <paramref name="autostart"/>, null in a sandbox), marks the run done and saves.
    /// </summary>
    public static FirstRunResult Run(SettingsStore store, AppSettings s, AutostartService? autostart, string exePath, Func<string, bool> cliExists)
    {
        if (s.FirstRunDone) return new FirstRunResult(false, false, false);
        s.Autostart = true;
        AutostartService.Apply(autostart, true, exePath);
        s.FirstRunDone = true;
        store.Save(s);
        return new FirstRunResult(true, cliExists("claude"), cliExists("codex"));
    }
}
