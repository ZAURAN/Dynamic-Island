namespace DynamicIsland;

/// <summary>Command line (interfaces «App entry»). Unknown arguments are ignored.</summary>
public sealed record AppArgs(
    string? Demo, string? DataDir, int? Port, string? ClaudeSettings, string? CodexHome,
    bool ConnectClaude, bool ConnectCodex, bool DisconnectAll, bool OpenSettings, bool Autostart,
    IReadOnlyList<string> Unknown)
{
    /// <summary><c>--demo</c> or <c>--data-dir</c>: never touches the Run key or the real agent configs.</summary>
    public bool IsSandboxed => Demo != null || DataDir != null;

    public static AppArgs Parse(IReadOnlyList<string> args)
    {
        string? demo = null, dataDir = null, claude = null, codex = null;
        int? port = null;
        bool connectClaude = false, connectCodex = false, disconnect = false, settings = false, autostart = false;
        var unknown = new List<string>();
        for (int i = 0; i < args.Count; i++)
        {
            string a = args[i];
            string? Next() => i + 1 < args.Count ? args[++i] : null;
            switch (a.ToLowerInvariant())
            {
                case "--demo": demo = Next() ?? "idle"; break;
                case "--data-dir": dataDir = Next(); break;
                case "--port": port = int.TryParse(Next(), out var p) && p is > 0 and < 65536 ? p : null; break;
                case "--claude-settings": claude = Next(); break;
                case "--codex-home": codex = Next(); break;
                case "--connect-claude": connectClaude = true; break;
                case "--connect-codex": connectCodex = true; break;
                case "--disconnect-all": disconnect = true; break;
                case "--settings": settings = true; break;
                case "--autostart": autostart = true; break;
                default: unknown.Add(a); break;
            }
        }
        return new AppArgs(demo, dataDir, port, claude, codex, connectClaude, connectCodex, disconnect, settings, autostart, unknown);
    }
}
