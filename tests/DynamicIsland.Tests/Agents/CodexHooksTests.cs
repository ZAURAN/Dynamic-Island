using System.Diagnostics;
using System.IO;
using System.Net;
using System.Net.Sockets;
using System.Text;
using System.Text.Json.Nodes;
using System.Windows.Threading;
using DynamicIsland.Core.Agents;
using DynamicIsland.Core.Hooks;
using DynamicIsland.Core.Island;
using DynamicIsland.Core.Settings;
using DynamicIsland.Features.Agents;
using DynamicIsland.Platform;
using DynamicIsland.UI.Composition;

namespace DynamicIsland.Tests.Agents;

/// <summary>Codex PermissionRequest hook: the entry, how Codex' Windows shells run it, and install into a temp CODEX_HOME.</summary>
public sealed class CodexHooksTests : IDisposable
{
    const string Token = "0123456789abcdef0123456789abcdef";
    readonly string _dir = Path.Combine(Path.GetTempPath(), "di-codex-hooks-" + Guid.NewGuid().ToString("N"));
    string CodexHome => Path.Combine(_dir, "codex-home");
    string HooksPath => Path.Combine(CodexHome, "hooks.json");
    string ConfigPath => Path.Combine(CodexHome, "config.toml");

    // a user's hooks.json with foreign hooks, an empty event and unicode
    const string ForeignHooks = """
    {
      "description": "мои хуки",
      "hooks": {
        "PreToolUse": [ { "matcher": "Bash", "hooks": [ { "type": "command", "command": "python guard.py", "commandWindows": "py guard.py", "timeout": 9 } ] } ],
        "PermissionRequest": [ { "matcher": "apply_patch", "hooks": [ { "type": "command", "command": "echo «свой»", "statusMessage": "проверяю" } ] } ],
        "Stop": []
      }
    }
    """;
    const string Config = "model = \"gpt-5\"\nnotify = [\"powershell.exe\", \"-File\", \"C:\\\\notify.ps1\"]\n\n[features]\nhooks = true\n";

    public CodexHooksTests() => Directory.CreateDirectory(CodexHome);

    public void Dispose() { try { Directory.Delete(_dir, true); } catch { } }

    // ───────────────────────────── the entry ─────────────────────────────

    [Fact]
    public void Codex_gets_only_a_PermissionRequest_hook_with_a_windows_command()
    {
        var e = Assert.Single(AgentHooks.ForCodex(51234, Token));
        Assert.Equal("PermissionRequest", e.EventName);
        Assert.Equal(AgentHooks.PermissionTimeoutSec, e.TimeoutSec);
        Assert.Contains("http://127.0.0.1:51234/di-hook/codex/" + Token, e.Command);
        Assert.NotNull(e.CommandWindows);
        Assert.Contains("http://127.0.0.1:51234/di-hook/codex/" + Token, e.CommandWindows);
        Assert.Contains("-m " + AgentHooks.PermissionCurlSec, e.CommandWindows);
    }

    /// <summary>
    /// Codex 0.160 on Windows (hooks/src/engine/command_runner.rs): with the session shell PowerShell it runs
    /// <c>powershell.exe -NoProfile -Command &lt;commandWindows&gt;</c>; without one <c>%COMSPEC% /C "&lt;commandWindows&gt;"</c>.
    /// The hook must post stdin as is, print the island's answer, and exit 0 either way (non-zero = Codex drops the decision).
    /// </summary>
    [Theory]
    [InlineData("powershell")]
    [InlineData("comspec")]
    public async Task Windows_command_posts_stdin_prints_the_answer_and_exits_0_in_both_codex_shells(string shell)
    {
        const string answer = """{"hookSpecificOutput":{"hookEventName":"PermissionRequest","decision":{"behavior":"allow"}}}""";
        const string payload = """{"session_id":"s1","hook_event_name":"PermissionRequest","cwd":"C:\\Проект","tool_name":"Bash","tool_input":{"command":"echo «привет»"}}""";
        var listener = new TcpListener(IPAddress.Loopback, 0);
        listener.Start();
        int port = ((IPEndPoint)listener.LocalEndpoint).Port;
        var received = ServeOnce(listener, answer);

        var run = Run(shell, AgentHooks.ForCodex(port, Token)[0].CommandWindows!, payload);
        var (path, body) = await received.WaitAsync(TimeSpan.FromSeconds(20));
        var (exit, stdout) = await run;
        listener.Stop();

        Assert.Equal("/di-hook/codex/" + Token, path);
        Assert.Equal(payload, body);
        Assert.Equal(answer, stdout.Trim());
        Assert.Equal(0, exit);
    }

    [Theory]
    [InlineData("powershell")]
    [InlineData("comspec")]
    public async Task Windows_command_exits_0_quickly_when_the_island_is_off(string shell)
    {
        var free = new TcpListener(IPAddress.Loopback, 0);
        free.Start();
        int port = ((IPEndPoint)free.LocalEndpoint).Port;
        free.Stop();                                           // nothing listens there now
        var sw = Stopwatch.StartNew();
        var (exit, stdout) = await Run(shell, AgentHooks.ForCodex(port, Token)[0].CommandWindows!, "{}");
        Assert.Equal(0, exit);
        Assert.Equal("", stdout.Trim());
        Assert.True(sw.Elapsed < TimeSpan.FromSeconds(8), $"took {sw.Elapsed.TotalSeconds:0.0} s");
    }

    /// <summary>The real hook server behind the real command: a full click answers in Claude's format, anything else → empty (terminal).</summary>
    [Theory]
    [InlineData(true, "allow")]
    [InlineData(false, "")]
    public async Task Codex_permission_through_the_hook_server_gets_the_island_answer_only_after_a_click(bool click, string behavior)
    {
        const string payload = """{"session_id":"019a0000-0000-7000-8000-00000000c0de","turn_id":"t-1","transcript_path":null,"cwd":"C:\\Проекты\\billing","hook_event_name":"PermissionRequest","model":"gpt-5.5","permission_mode":"default","tool_name":"Bash","tool_input":{"command":"cargo test","description":"run the tests"}}""";
        var free = new TcpListener(IPAddress.Loopback, 0);
        free.Start();
        int port = ((IPEndPoint)free.LocalEndpoint).Port;
        free.Stop();
        using var ready = new ManualResetEventSlim();
        Dispatcher? ui = null;
        var thread = new Thread(() => { ui = Dispatcher.CurrentDispatcher; ready.Set(); Dispatcher.Run(); }) { IsBackground = true };
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
        ready.Wait();
        var settings = new AppSettings { ApprovalTimeoutSec = 60 };
        var hub = ui!.Invoke(() => new AgentHub());
        var server = ui.Invoke(() => new HookServer(port, Token, hub, () => settings, ui, () => { }));
        server.CanShowPermission = () => click;          // no click possible (island hidden) → the server must not wait
        try
        {
            Assert.True(server.Start());
            var raised = new TaskCompletionSource<AgentPermission>(TaskCreationOptions.RunContinuationsAsynchronously);
            ui.Invoke(() => hub.PermissionRaised += p => raised.TrySetResult(p));
            var run = Run("powershell", AgentHooks.ForCodex(port, Token)[0].CommandWindows!, payload);
            if (click)
            {
                var p = await raised.Task.WaitAsync(TimeSpan.FromSeconds(20));
                Assert.Equal((AgentProvider.Codex, "Запускает cargo test"), (p.Provider, p.Action));
                Assert.Equal("billing", ui.Invoke(() => hub.Sessions.Single().ProjectName));
                await Task.Delay(300);
                Assert.False(run.IsCompleted, "answered before the click");
                ui.Invoke(() => hub.Resolve(p.RequestId, PermissionDecision.Allow));   // what FullClick on «Разрешить» does
            }
            var (exit, stdout) = await run;
            Assert.Equal(0, exit);
            if (behavior == "") { Assert.Equal("", stdout.Trim()); return; }
            var output = JsonNode.Parse(stdout)!["hookSpecificOutput"]!;
            Assert.Equal(("PermissionRequest", behavior), ((string)output["hookEventName"]!, (string)output["decision"]!["behavior"]!));
        }
        finally
        {
            server.Stop();
            ui.InvokeShutdown();
        }
    }

    /// <summary>Git Bash — the shell Claude Code runs hooks in on Windows when Git is installed (else PowerShell); null if absent.</summary>
    internal static string? GitBash() =>
        new[] { Environment.GetEnvironmentVariable("CLAUDE_CODE_GIT_BASH_PATH"),
                Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles), "Git", "bin", "bash.exe") }
            .FirstOrDefault(p => !string.IsNullOrEmpty(p) && File.Exists(p));

    internal static async Task<(int Exit, string Stdout)> Run(string shell, string command, string stdin)
    {
        var psi = new ProcessStartInfo { UseShellExecute = false, CreateNoWindow = true, RedirectStandardInput = true, RedirectStandardOutput = true, RedirectStandardError = true };
        if (shell == "bash")
        {
            psi.FileName = GitBash() ?? throw new InvalidOperationException("Git Bash not found");
            foreach (var a in new[] { "-c", command }) psi.ArgumentList.Add(a);
        }
        else if (shell == "powershell")
        {
            psi.FileName = "powershell.exe";
            foreach (var a in new[] { "-NoProfile", "-Command", command }) psi.ArgumentList.Add(a);   // MSVC quoting, like Rust's Command::arg
        }
        else
        {
            psi.FileName = Environment.GetEnvironmentVariable("COMSPEC") ?? "cmd.exe";
            psi.Arguments = $"/C \"{command}\"";                                                     // Codex: raw_arg(format!("\"{command}\""))
        }
        using var p = Process.Start(psi)!;
        var output = p.StandardOutput.ReadToEndAsync();
        _ = p.StandardError.ReadToEndAsync();
        await p.StandardInput.BaseStream.WriteAsync(Encoding.UTF8.GetBytes(stdin));
        p.StandardInput.Close();
        await p.WaitForExitAsync().WaitAsync(TimeSpan.FromSeconds(30));
        return (p.ExitCode, await output);
    }

    /// <summary>Minimal HTTP/1.1: one request, returns (path, body as UTF-8), answers <paramref name="answer"/>.</summary>
    internal static async Task<(string Path, string Body)> ServeOnce(TcpListener listener, string answer)
    {
        using var client = await listener.AcceptTcpClientAsync();
        var stream = client.GetStream();
        var buffer = new MemoryStream();
        var chunk = new byte[4096];
        int headEnd;
        while ((headEnd = IndexOf(buffer.ToArray(), "\r\n\r\n"u8.ToArray())) < 0)
            buffer.Write(chunk, 0, await stream.ReadAsync(chunk));
        var all = buffer.ToArray();
        var head = Encoding.ASCII.GetString(all, 0, headEnd).Split("\r\n");
        int length = int.Parse(head.First(l => l.StartsWith("Content-Length:", StringComparison.OrdinalIgnoreCase)).Split(':')[1].Trim());
        var body = new MemoryStream();
        body.Write(all, headEnd + 4, all.Length - headEnd - 4);
        while (body.Length < length) body.Write(chunk, 0, await stream.ReadAsync(chunk));
        var reply = Encoding.UTF8.GetBytes(answer);
        await stream.WriteAsync(Encoding.ASCII.GetBytes($"HTTP/1.1 200 OK\r\nContent-Length: {reply.Length}\r\nConnection: close\r\n\r\n"));
        await stream.WriteAsync(reply);
        return (head[0].Split(' ')[1], Encoding.UTF8.GetString(body.ToArray()));
    }

    static int IndexOf(byte[] data, byte[] what) => data.AsSpan().IndexOf(what);

    // ───────────────────────────── install into <codex-home> ─────────────────────────────

    (FeatureContext Ctx, SettingsStore Store) Context(params string[] args)
    {
        var store = new SettingsStore(Path.Combine(_dir, "settings.json"));
        var s = store.Load();
        s.HookToken = Token;
        s.HookPort = 51234;
        store.Save(s);
        var parsed = AppArgs.Parse(args);
        var paths = new AppPaths(Path.Combine(_dir, "data"), null, CodexHome);
        return (new FeatureContext(new ActivityHub(), paths, store, store.Load(), Dispatcher.CurrentDispatcher, isDemo: false, parsed), store);
    }

    static IEnumerable<string> Commands(JsonNode root, string evt) =>
        root["hooks"]?[evt] is JsonArray groups ? groups.SelectMany(g => g!["hooks"]!.AsArray()).Select(h => (string)h!["command"]!) : [];

    [Fact]
    public void Connect_codex_adds_our_hook_keeps_foreign_ones_and_never_writes_config_toml()
    {
        File.WriteAllText(HooksPath, ForeignHooks);
        File.WriteAllText(ConfigPath, Config);
        var configBefore = File.ReadAllBytes(ConfigPath);
        var configTime = File.GetLastWriteTimeUtc(ConfigPath);
        var (ctx, store) = Context("--codex-home", CodexHome, "--connect-codex");

        new AgentsModule().HandleCommandLine(ctx);

        var root = JsonNode.Parse(File.ReadAllText(HooksPath))!;
        Assert.Equal("мои хуки", (string)root["description"]!);
        Assert.Equal(["python guard.py"], Commands(root, "PreToolUse"));
        Assert.Equal("py guard.py", (string)root["hooks"]!["PreToolUse"]![0]!["hooks"]![0]!["commandWindows"]!);
        var permission = Commands(root, "PermissionRequest").ToList();
        Assert.Equal("echo «свой»", permission[0]);
        Assert.Contains("/di-hook/codex/" + Token, permission[1]);
        var ours = root["hooks"]!["PermissionRequest"]![1]!["hooks"]![0]!;
        Assert.Equal(AgentHooks.ForCodex(51234, Token)[0].CommandWindows, (string)ours["commandWindows"]!);
        Assert.Equal(330, (int)ours["timeout"]!);
        Assert.NotNull(root["hooks"]!["Stop"]);                                    // untouched empty event stays
        Assert.Single(Directory.GetFiles(CodexHome, "hooks.json.dynamic-island-*.bak"));
        Assert.Equal(configBefore, File.ReadAllBytes(ConfigPath));
        Assert.Equal(configTime, File.GetLastWriteTimeUtc(ConfigPath));
        Assert.Equal([ConfigPath], Directory.GetFiles(CodexHome, "config.toml*"));             // no backup or temp file of it either
        Assert.True(store.Load().CodexApprovalsConnected);
    }

    [Fact]
    public void Connect_twice_keeps_one_entry_and_disconnect_all_restores_the_foreign_file_in_meaning()
    {
        File.WriteAllText(HooksPath, ForeignHooks);
        var (connect, store) = Context("--codex-home", CodexHome, "--connect-codex");
        new AgentsModule().HandleCommandLine(connect);
        new AgentsModule().HandleCommandLine(connect);
        Assert.Single(Commands(JsonNode.Parse(File.ReadAllText(HooksPath))!, "PermissionRequest"), c => c.Contains(HooksJsonInstaller.Marker));

        var (disconnect, _) = Context("--codex-home", CodexHome, "--disconnect-all");
        new AgentsModule().HandleCommandLine(disconnect);

        Assert.Equal(JsonNode.Parse(ForeignHooks)!.ToJsonString(), JsonNode.Parse(File.ReadAllText(HooksPath))!.ToJsonString());
        Assert.False(store.Load().CodexApprovalsConnected);
    }

    [Fact]
    public void Connect_creates_a_missing_hooks_json_and_disconnect_leaves_no_trace_of_ours()
    {
        var (ctx, _) = Context("--codex-home", CodexHome, "--connect-codex");
        new AgentsModule().HandleCommandLine(ctx);
        Assert.True(HooksJsonInstaller.IsInstalled(HooksPath));
        Assert.False(File.Exists(ConfigPath));

        AgentsModule.DisconnectCodex(ctx);
        Assert.False(HooksJsonInstaller.IsInstalled(HooksPath));
        Assert.False(File.Exists(ConfigPath));
    }

    [Fact]
    public void Sandboxed_run_without_codex_home_flag_never_writes()
    {
        var (ctx, store) = Context("--data-dir", _dir, "--connect-codex");   // paths point at the temp home, but no --codex-home was given
        new AgentsModule().HandleCommandLine(ctx);
        Assert.False(File.Exists(HooksPath));
        Assert.False(store.Load().CodexApprovalsConnected);
    }

    [Fact]
    public void Broken_hooks_json_is_left_as_is()
    {
        File.WriteAllText(HooksPath, "{ \"hooks\": { ");
        var (ctx, _) = Context("--codex-home", CodexHome);
        var ex = Assert.Throws<HooksConfigException>(() => AgentsModule.ConnectCodex(ctx));
        Assert.Contains("hooks.json", ex.Message);
        Assert.Equal("{ \"hooks\": { ", File.ReadAllText(HooksPath));
    }
}
