using System.Diagnostics;
using System.IO;
using System.Text;
using DynamicIsland.Core.Chat;
using DynamicIsland.Core.Settings;
using DynamicIsland.Platform;

namespace DynamicIsland.Tests.Chat;

public sealed class CliLocatorTests : IDisposable
{
    readonly string _a = Path.Combine(Path.GetTempPath(), "di-cli-a-" + Guid.NewGuid().ToString("N"));
    readonly string _b = Path.Combine(Path.GetTempPath(), "di-cli-b-" + Guid.NewGuid().ToString("N"));

    public CliLocatorTests() { Directory.CreateDirectory(_a); Directory.CreateDirectory(_b); }
    public void Dispose() { foreach (var d in new[] { _a, _b }) try { Directory.Delete(d, true); } catch { } }

    [Fact]
    public void Prefers_exe_over_cmd_and_returns_null_when_missing()
    {
        File.WriteAllText(Path.Combine(_a, "tool.cmd"), "@echo off");
        File.WriteAllText(Path.Combine(_b, "tool.exe"), "");
        File.WriteAllText(Path.Combine(_a, "only.cmd"), "@echo off");
        var cli = new CliLocator([_a, _b]);
        Assert.Equal(Path.Combine(_b, "tool.exe"), cli.Find("tool"));
        Assert.Equal(Path.Combine(_a, "only.cmd"), cli.Find("only"));
        Assert.Null(cli.Find("absent"));
    }

    [Fact]
    public void Default_search_covers_path_and_the_npm_folder()
    {
        var dirs = CliLocator.DefaultSearchDirs();
        var npm = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "npm");
        Assert.Contains(dirs, d => string.Equals(d.TrimEnd('\\'), npm, StringComparison.OrdinalIgnoreCase));
        Assert.Contains(dirs, d => string.Equals(d.TrimEnd('\\'), Environment.SystemDirectory, StringComparison.OrdinalIgnoreCase));
    }

    [Fact]
    public void Cmd_runs_through_cmd_exe_with_every_argument_quoted()
    {
        var psi = new CliLocator([_a]).Build(@"C:\npm\claude.cmd", ["-p", "--tools", "", @"C:\a b\s.json"]);
        Assert.EndsWith("cmd.exe", psi.FileName, StringComparison.OrdinalIgnoreCase);
        Assert.Equal("""/d /s /c ""C:\npm\claude.cmd" "-p" "--tools" "" "C:\a b\s.json"" """.TrimEnd(), psi.Arguments);
        Assert.False(psi.UseShellExecute);
    }

    [Fact]
    public void Exe_runs_directly_with_an_argument_list()
    {
        var psi = new CliLocator([_a]).Build(@"C:\bin\claude.exe", ["-p", ""]);
        Assert.Equal(@"C:\bin\claude.exe", psi.FileName);
        Assert.Equal(["-p", ""], psi.ArgumentList);
    }

    [Theory]
    [InlineData("say \"hi\"")]
    [InlineData("%PATH%")]
    [InlineData("a\nb")]
    public void Cmd_refuses_arguments_cmd_exe_would_reinterpret(string arg)
    {
        Assert.Throws<ArgumentException>(() => new CliLocator([_a]).Build(@"C:\npm\claude.cmd", [arg]));
    }
}

/// <summary>ChatRunner against fake <c>claude.cmd</c> / <c>codex.cmd</c> written into a temp folder.</summary>
public sealed class ChatRunnerTests : IDisposable
{
    readonly string _root = Path.Combine(Path.GetTempPath(), "di-chat-" + Guid.NewGuid().ToString("N"));
    readonly string _bin;
    readonly AppPaths _paths;
    readonly List<ChatEvent> _events = new();

    public ChatRunnerTests()
    {
        _bin = Path.Combine(_root, "bin");
        Directory.CreateDirectory(_bin);
        _paths = new AppPaths(Path.Combine(_root, "data"));
        _paths.EnsureCreated();
    }

    public void Dispose() { try { Directory.Delete(_root, true); } catch { } }

    string Bin(string file) => Path.Combine(_bin, file);

    void Fake(string name, params string[] lines) =>
        File.WriteAllText(Bin(name + ".cmd"), "@echo off\r\n" + string.Join("\r\n", lines) + "\r\n", new UTF8Encoding(false));

    ChatRunner Runner() => new(new CliLocator([_bin]), _paths);

    Task Run(ChatRunner r, ChatProvider p, string prompt, string? resume, CancellationToken ct = default) =>
        r.RunAsync(p, prompt, resume, e => { lock (_events) _events.Add(e); }, ct);

    ChatEvent[] Events() { lock (_events) return _events.ToArray(); }

    const string Record = """findstr "^" > "%~dp0stdin.txt" """;
    const string RecordArgs = """echo %*> "%~dp0args.txt" """;
    const string RecordCwd = """cd > "%~dp0cwd.txt" """;

    [Fact]
    public async Task Question_goes_through_stdin_unchanged_and_is_never_executed()
    {
        var marker = Bin("pwned.txt");
        var prompt = $"Скажи \"да\" & echo pwned > \"{marker}\" | more ^ %PATH% !x! <тест>";
        Fake("claude", Record, RecordArgs, RecordCwd,
            """echo {"type":"system","subtype":"init","session_id":"S1"}""",
            """echo {"type":"result","subtype":"success","is_error":false,"result":"ok"}""");

        await Run(Runner(), ChatProvider.Claude, prompt, null);

        Assert.Equal([new ChatSessionStarted("S1"), new ChatCompleted("ok")], Events());
        Assert.Equal(prompt, File.ReadAllText(Bin("stdin.txt"), Encoding.UTF8).TrimEnd('\r', '\n'));
        Assert.False(File.Exists(marker));
        var args = File.ReadAllText(Bin("args.txt"));
        Assert.DoesNotContain("Скажи", args);
        Assert.DoesNotContain("--resume", args);
        Assert.Equal(_paths.ChatWorkspace, File.ReadAllText(Bin("cwd.txt")).Trim());
    }

    [Fact]
    public async Task Claude_runs_with_stream_json_no_tools_no_hooks_and_resumes_by_id()
    {
        Fake("claude", RecordArgs, """echo {"type":"result","is_error":false,"result":"ok"}""");
        await Run(Runner(), ChatProvider.Claude, "q", "S1");

        var args = File.ReadAllText(Bin("args.txt"));
        var settings = Path.Combine(_paths.LocalDir, "chat-settings.json");
        Assert.Contains("\"-p\" \"--output-format\" \"stream-json\" \"--verbose\" \"--include-partial-messages\" \"--tools\" \"\"", args);
        Assert.Contains($"\"--settings\" \"{settings}\"", args);
        Assert.Contains("\"--resume\" \"S1\"", args);
        Assert.Contains("\"disableAllHooks\":true", File.ReadAllText(settings).Replace(" ", ""));
    }

    [Fact]
    public async Task Codex_runs_exec_json_read_only_and_resumes_by_thread_id()
    {
        Fake("codex", RecordArgs, Record,
            """echo {"type":"thread.started","thread_id":"T1"}""",
            """echo {"type":"item.completed","item":{"id":"item_0","type":"agent_message","text":"ok"}}""",
            """echo {"type":"turn.completed"}""");
        var r = Runner();

        await Run(r, ChatProvider.Codex, "вопрос", null);
        Assert.Equal([new ChatSessionStarted("T1"), new ChatTextReplace("ok"), new ChatCompleted(null)], Events());
        var args = File.ReadAllText(Bin("args.txt")).Trim();
        Assert.Equal($"\"exec\" \"--json\" \"--skip-git-repo-check\" \"-s\" \"read-only\" \"--disable\" \"hooks\" \"-C\" \"{_paths.ChatWorkspace}\" \"-\"", args);
        Assert.Equal("вопрос", File.ReadAllText(Bin("stdin.txt"), Encoding.UTF8).TrimEnd('\r', '\n'));

        await Run(r, ChatProvider.Codex, "ещё", "T1");
        args = File.ReadAllText(Bin("args.txt")).Trim();
        Assert.StartsWith("\"exec\" \"resume\" \"T1\" \"--json\" \"--skip-git-repo-check\"", args);
        Assert.Contains("\"sandbox_mode=read-only\"", args);
        Assert.EndsWith("\"-\"", args);
    }

    [Fact]
    public async Task Nonzero_exit_without_a_result_fails_with_the_last_stderr_line()
    {
        Fake("claude", "echo first line 1>&2", "echo Error: boom 1>&2", "exit /b 3");
        await Run(Runner(), ChatProvider.Claude, "q", null);
        var f = Assert.IsType<ChatFailed>(Assert.Single(Events()));
        Assert.Contains("Error: boom", f.Message);
        Assert.DoesNotContain("first line", f.Message);
    }

    [Theory]
    [InlineData(ChatProvider.Claude, "npm i -g @anthropic-ai/claude-code")]
    [InlineData(ChatProvider.Codex, "npm i -g @openai/codex")]
    public async Task Missing_cli_is_unavailable_and_fails_with_an_install_hint(ChatProvider p, string hint)
    {
        var r = Runner();
        Assert.False(r.IsAvailable(p));
        await Run(r, p, "q", null);
        Assert.Contains(hint, Assert.IsType<ChatFailed>(Assert.Single(Events())).Message);
        Fake(p == ChatProvider.Claude ? "claude" : "codex", "exit /b 0");
        Assert.True(r.IsAvailable(p));
    }

    // A grandchild (ping) holds ping.txt open: once it can be opened exclusively, the whole tree is gone.
    const string Hang = """ping -n 30 127.0.0.1 > "%~dp0ping.txt" """;

    [Fact]
    public async Task Stop_kills_the_whole_process_tree()
    {
        Fake("claude", """echo {"type":"system","subtype":"init","session_id":"S1"}""", Hang);
        using var cts = new CancellationTokenSource();
        var run = Run(Runner(), ChatProvider.Claude, "q", null, cts.Token);
        Assert.True(await Until(() => IsLocked(Bin("ping.txt")), 10), "fake CLI did not start its child");

        cts.Cancel();
        Assert.Same(run, await Task.WhenAny(run, Task.Delay(10_000)));
        Assert.True(await Until(() => !IsLocked(Bin("ping.txt")), 5), "child process survived Stop");
        Assert.DoesNotContain(Events(), e => e is ChatFailed or ChatCompleted);
    }

    [Fact]
    public async Task Silence_longer_than_the_timeout_kills_the_tree_and_fails()
    {
        Fake("claude", """echo {"type":"system","subtype":"init","session_id":"S1"}""", Hang);
        var r = Runner();
        r.IdleTimeout = TimeSpan.FromSeconds(1.5);
        var run = Run(r, ChatProvider.Claude, "q", null);

        Assert.Same(run, await Task.WhenAny(run, Task.Delay(15_000)));
        Assert.Equal(new ChatFailed("Нет ответа 5 минут"), Events()[^1]);
        Assert.True(await Until(() => !IsLocked(Bin("ping.txt")), 5), "child process survived the timeout");
    }

    static bool IsLocked(string path)
    {
        if (!File.Exists(path)) return false;
        try { using var _ = new FileStream(path, FileMode.Open, FileAccess.ReadWrite, FileShare.None); return false; }
        catch (IOException) { return true; }
    }

    static async Task<bool> Until(Func<bool> condition, double seconds)
    {
        var sw = Stopwatch.StartNew();
        while (sw.Elapsed.TotalSeconds < seconds)
        {
            if (condition()) return true;
            await Task.Delay(100);
        }
        return condition();
    }
}
