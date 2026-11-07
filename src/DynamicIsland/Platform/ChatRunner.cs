using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Text;
using DynamicIsland.Core.Chat;
using DynamicIsland.Core.Settings;

namespace DynamicIsland.Platform;

/// <summary>
/// Runs one chat turn on the installed <c>claude</c> / <c>codex</c> CLI (the user's subscription, no API keys).
/// The question goes through stdin (UTF-8, no BOM), never argv; cwd = <see cref="AppPaths.ChatWorkspace"/>.
/// Hooks are off, so the island's own chat never shows up as an agent.
/// </summary>
public sealed class ChatRunner(CliLocator cli, AppPaths paths)
{
    static readonly UTF8Encoding Utf8 = new(false);

    /// <summary>No stdout/stderr output for this long → kill the tree, <c>ChatFailed("Нет ответа 5 минут")</c>.</summary>
    internal TimeSpan IdleTimeout { get; set; } = TimeSpan.FromMinutes(5);

    static string ExeName(ChatProvider p) => p == ChatProvider.Claude ? "claude" : "codex";
    static string DisplayName(ChatProvider p) => p == ChatProvider.Claude ? "Claude Code" : "Codex";

    /// <summary>Probes the disk each call (cheap), so a CLI installed while the island runs shows up.</summary>
    public bool IsAvailable(ChatProvider p) => cli.Find(ExeName(p)) != null;

    public static string InstallHint(ChatProvider p) => p == ChatProvider.Claude
        ? "Claude Code не установлен. Установите: npm i -g @anthropic-ai/claude-code — и войдите командой «claude»."
        : "Codex не установлен. Установите: npm i -g @openai/codex — и войдите командой «codex login».";

    /// <summary>
    /// <paramref name="onEvent"/> is called on a worker thread — the caller marshals to the UI.
    /// Cancel → the whole process tree is killed and nothing more is reported.
    /// </summary>
    public async Task RunAsync(ChatProvider p, string prompt, string? resumeSessionId, Action<ChatEvent> onEvent, CancellationToken ct)
    {
        var exe = cli.Find(ExeName(p));
        if (exe == null) { onEvent(new ChatFailed(InstallHint(p))); return; }

        Process proc;
        try
        {
            Directory.CreateDirectory(paths.ChatWorkspace);
            var psi = cli.Build(exe, p == ChatProvider.Claude ? ClaudeArgs(resumeSessionId) : CodexArgs(resumeSessionId));
            psi.WorkingDirectory = paths.ChatWorkspace;
            psi.RedirectStandardInput = psi.RedirectStandardOutput = psi.RedirectStandardError = true;
            psi.StandardInputEncoding = Utf8;
            psi.StandardOutputEncoding = psi.StandardErrorEncoding = Encoding.UTF8;
            proc = Process.Start(psi) ?? throw new InvalidOperationException("Process.Start returned null");
        }
        catch (Exception ex) when (ex is Win32Exception or IOException or InvalidOperationException or ArgumentException or UnauthorizedAccessException)
        {
            Log.Error(ex, "chat: start " + ExeName(p));
            onEvent(new ChatFailed($"Не удалось запустить {DisplayName(p)}: {ex.Message}"));
            return;
        }

        using (proc)
        {
            bool timedOut = false, finished = false;
            string? lastErr = null;
            using var idle = new CancellationTokenSource();
            var timeout = IdleTimeout;
            void Touch() { try { idle.CancelAfter(timeout); } catch (ObjectDisposedException) { } }
            using var onIdle = idle.Token.Register(() => { timedOut = true; Kill(proc); });
            using var onCancel = ct.Register(() => Kill(proc));
            idle.CancelAfter(timeout);
            var sw = Stopwatch.StartNew();

            var errTask = Task.Run(async () =>
            {
                string? l;
                while ((l = await proc.StandardError.ReadLineAsync().ConfigureAwait(false)) != null)
                {
                    Touch();
                    if (l.Trim().Length > 0) lastErr = l.Trim();
                }
            });
            _ = WriteStdinAsync(proc, prompt);

            try
            {
                string? line;
                while (!finished && (line = await proc.StandardOutput.ReadLineAsync().ConfigureAwait(false)) != null)
                {
                    Touch();
                    if (ct.IsCancellationRequested) break;
                    var events = p == ChatProvider.Claude ? ClaudeStreamParser.Parse(line) : CodexStreamParser.Parse(line);
                    foreach (var e in events)
                    {
                        onEvent(e);
                        if (e is ChatCompleted or ChatFailed) { finished = true; break; }
                    }
                }
            }
            catch (IOException ex) { Log.Warn(ex, "chat: stdout"); }

            // The answer is in; give the CLI a moment to exit on its own, then clean up whatever is left.
            if (!await WaitExitAsync(proc, TimeSpan.FromSeconds(finished ? 5 : 2)).ConfigureAwait(false)) Kill(proc);
            await WaitExitAsync(proc, TimeSpan.FromSeconds(5)).ConfigureAwait(false);
            await Task.WhenAny(errTask, Task.Delay(2000)).ConfigureAwait(false);   // an orphan may hold stderr open

            int? code = proc.HasExited ? proc.ExitCode : null;
            Log.Info($"chat: {ExeName(p)} resume={resumeSessionId != null} exit={code?.ToString() ?? "?"} " +
                     $"{(finished ? "answered" : ct.IsCancellationRequested ? "stopped" : timedOut ? "timed out" : "no result")} in {sw.ElapsedMilliseconds} ms");
            if (finished || ct.IsCancellationRequested) return;
            if (timedOut) onEvent(new ChatFailed("Нет ответа 5 минут"));
            else if (code is not null and not 0)
                onEvent(new ChatFailed(lastErr != null
                    ? $"{DisplayName(p)} завершился с ошибкой: {lastErr}"
                    : $"{DisplayName(p)} завершился с ошибкой (код {code})."));
            else onEvent(new ChatCompleted(null));
        }
    }

    // ponytail: --strict-mcp-config + --disable-slash-commands keep the user's MCP servers and skills out of a chat
    // question (measured: ~435k cache tokens for «да» with them); drop them only if the chat needs those again.
    List<string> ClaudeArgs(string? resume)
    {
        var settings = Path.Combine(paths.LocalDir, "chat-settings.json");
        File.WriteAllText(settings, """{"disableAllHooks":true}""", Utf8);
        var args = new List<string>
        {
            "-p", "--output-format", "stream-json", "--verbose", "--include-partial-messages", "--tools", "",
            "--strict-mcp-config", "--disable-slash-commands", "--settings", settings,
        };
        if (resume != null) args.AddRange(["--resume", resume]);
        return args;
    }

    // `exec resume` rejects -s/-C (codex 0.160.0): the sandbox goes through -c, the cwd through WorkingDirectory.
    List<string> CodexArgs(string? resume) => resume == null
        ? ["exec", "--json", "--skip-git-repo-check", "-s", "read-only", "--disable", "hooks", "-C", paths.ChatWorkspace, "-"]
        : ["exec", "resume", resume, "--json", "--skip-git-repo-check", "--disable", "hooks", "-c", "sandbox_mode=read-only", "-"];

    static async Task WriteStdinAsync(Process proc, string prompt)
    {
        try
        {
            await proc.StandardInput.WriteAsync(prompt).ConfigureAwait(false);
            proc.StandardInput.Close();
        }
        catch (Exception ex) when (ex is IOException or ObjectDisposedException or InvalidOperationException)
        {
            // the CLI exited before reading the question; its exit code / stderr tell the user why
        }
    }

    static async Task<bool> WaitExitAsync(Process proc, TimeSpan timeout)
    {
        using var cts = new CancellationTokenSource(timeout);
        try { await proc.WaitForExitAsync(cts.Token).ConfigureAwait(false); return true; }
        catch (OperationCanceledException) { return false; }
        catch (InvalidOperationException) { return true; }
    }

    static void Kill(Process proc)
    {
        try { if (!proc.HasExited) proc.Kill(entireProcessTree: true); }
        catch (Exception ex) when (ex is InvalidOperationException or Win32Exception or NotSupportedException or AggregateException)
        {
            Log.Warn(ex, "chat: kill");
        }
    }
}
