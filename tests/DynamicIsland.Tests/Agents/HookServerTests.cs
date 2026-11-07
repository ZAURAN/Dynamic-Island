using System.Diagnostics;
using System.IO;
using System.Net;
using System.Net.Http;
using System.Net.Sockets;
using System.Text;
using System.Text.Json;
using System.Windows.Threading;
using DynamicIsland.Core.Agents;
using DynamicIsland.Core.Settings;
using DynamicIsland.Platform;

namespace DynamicIsland.Tests.Agents;

/// <summary>Real loopback HTTP against the hook server; the hub lives on its own dispatcher thread like in the app.</summary>
public sealed class HookServerTests : IDisposable
{
    const string Token = "0123456789abcdef0123456789abcdef";
    readonly Dispatcher _ui;
    readonly AgentHub _hub;
    readonly AppSettings _settings = new() { ApprovalTimeoutSec = 60 };
    readonly HookServer _server;
    readonly int _port = FreePort();
    readonly HttpClient _http = new() { Timeout = TimeSpan.FromSeconds(20) };
    int _settingsShown;

    public HookServerTests()
    {
        using var ready = new ManualResetEventSlim();
        Dispatcher? ui = null;
        var t = new Thread(() => { ui = Dispatcher.CurrentDispatcher; ready.Set(); Dispatcher.Run(); }) { IsBackground = true };
        t.SetApartmentState(ApartmentState.STA);
        t.Start();
        ready.Wait();
        _ui = ui!;
        _hub = _ui.Invoke(() => new AgentHub());
        _server = _ui.Invoke(() => new HookServer(_port, Token, _hub, () => _settings, _ui, () => _settingsShown++));
        Assert.True(_server.Start());
    }

    public void Dispose()
    {
        _server.Stop();
        _http.Dispose();
        _ui.InvokeShutdown();
    }

    static int FreePort()
    {
        var l = new TcpListener(IPAddress.Loopback, 0);
        l.Start();
        int p = ((IPEndPoint)l.LocalEndpoint).Port;
        l.Stop();
        return p;
    }

    string Url(string provider = "claude", string token = Token) => $"http://127.0.0.1:{_port}/di-hook/{provider}/{token}";

    Task<HttpResponseMessage> Post(string body, string? url = null) =>
        _http.PostAsync(url ?? Url(), new StringContent(body, Encoding.UTF8, "application/json"));

    static string Event(string name, string extra = "") =>
        $$"""{"session_id":"s-1","cwd":"C:\\dev\\app","hook_event_name":"{{name}}"{{extra}}}""";

    const string PermissionExtra = ",\"tool_name\":\"Bash\",\"tool_input\":{\"command\":\"npm test\"}";

    async Task<T> OnUi<T>(Func<T> f, Func<T, bool> until)
    {
        var sw = Stopwatch.StartNew();
        while (true)
        {
            var v = _ui.Invoke(f);
            if (until(v) || sw.Elapsed > TimeSpan.FromSeconds(5)) return v;
            await Task.Delay(20);
        }
    }

    Task<AgentPermission> NextPermission()
    {
        var tcs = new TaskCompletionSource<AgentPermission>(TaskCreationOptions.RunContinuationsAsynchronously);
        _ui.Invoke(() => _hub.PermissionRaised += p => tcs.TrySetResult(p));
        return tcs.Task;
    }

    [Fact]
    public async Task Event_answers_200_with_empty_body_at_once_and_reaches_the_hub()
    {
        var sw = Stopwatch.StartNew();
        using var resp = await Post(Event("PreToolUse", ",\"tool_name\":\"Edit\",\"tool_input\":{\"file_path\":\"C:\\\\a\\\\App.cs\"}"));
        Assert.Equal(HttpStatusCode.OK, resp.StatusCode);
        Assert.Equal("", await resp.Content.ReadAsStringAsync());
        Assert.True(sw.ElapsedMilliseconds < 1500, $"took {sw.ElapsedMilliseconds} ms");

        var action = await OnUi(() => _hub.Sessions.FirstOrDefault()?.Action, a => a != null);
        Assert.Equal("Правит App.cs", action);
    }

    [Fact]
    public async Task Codex_route_is_accepted_too()
    {
        using var resp = await Post(Event("SessionStart"), Url("codex"));
        Assert.Equal(HttpStatusCode.OK, resp.StatusCode);
        var provider = await OnUi(() => _hub.Sessions.FirstOrDefault()?.Provider, p => p != null);
        Assert.Equal(AgentProvider.Codex, provider);
    }

    [Theory]
    [InlineData(PermissionDecision.Allow, "allow")]
    [InlineData(PermissionDecision.Deny, "deny")]
    public async Task Permission_waits_for_the_island_and_returns_the_decision(PermissionDecision decision, string behavior)
    {
        var raised = NextPermission();
        var post = Post(Event("PermissionRequest", PermissionExtra));

        var p = await raised.WaitAsync(TimeSpan.FromSeconds(5));
        Assert.Equal("Запускает npm test", p.Action);
        await Task.Delay(200);
        Assert.False(post.IsCompleted, "answered before the user decided");

        _ui.Invoke(() => _hub.Resolve(p.RequestId, decision));
        using var resp = await post.WaitAsync(TimeSpan.FromSeconds(5));
        Assert.Equal(HttpStatusCode.OK, resp.StatusCode);
        using var json = JsonDocument.Parse(await resp.Content.ReadAsStringAsync());
        var output = json.RootElement.GetProperty("hookSpecificOutput");
        Assert.Equal("PermissionRequest", output.GetProperty("hookEventName").GetString());
        Assert.Equal(behavior, output.GetProperty("decision").GetProperty("behavior").GetString());
    }

    [Fact]
    public async Task Permission_answered_in_the_island_never_looks_like_waiting_in_the_terminal()
    {
        var terminalLike = 0;
        _ui.Invoke(() => _hub.Changed += () =>
        {
            if (_hub.Sessions.Any(s => s.State == AgentState.WaitingPermission && s.Pending == null)) terminalLike++;
        });
        var raised = NextPermission();
        var post = Post(Event("PermissionRequest", PermissionExtra));
        var p = await raised.WaitAsync(TimeSpan.FromSeconds(5));
        _ui.Invoke(() => _hub.Resolve(p.RequestId, PermissionDecision.Allow));
        (await post).Dispose();
        Assert.Equal(0, _ui.Invoke(() => terminalLike));
    }

    [Fact]
    public async Task Permission_with_island_answers_off_returns_empty_at_once()
    {
        _settings.ApprovalsInIsland = false;
        var sw = Stopwatch.StartNew();
        using var resp = await Post(Event("PermissionRequest", PermissionExtra));
        Assert.Equal(HttpStatusCode.OK, resp.StatusCode);
        Assert.Equal("", await resp.Content.ReadAsStringAsync());
        Assert.True(sw.ElapsedMilliseconds < 1500, $"took {sw.ElapsedMilliseconds} ms");
        // still shown as «waiting in the terminal»
        var state = await OnUi(() => _hub.Sessions.FirstOrDefault()?.State, s => s != null);
        Assert.Equal(AgentState.WaitingPermission, state);
    }

    [Fact]
    public async Task Permission_with_hidden_island_returns_empty_at_once()
    {
        _server.CanShowPermission = () => false;
        using var resp = await Post(Event("PermissionRequest", PermissionExtra));
        Assert.Equal("", await resp.Content.ReadAsStringAsync());
    }

    [Fact]
    public async Task Permission_is_answered_by_the_deadline_even_when_the_ui_thread_hangs()
    {
        _settings.ApprovalTimeoutSec = 15;                       // the shortest allowed
        var raised = 0;
        _ui.Invoke(() => _hub.PermissionRaised += _ => raised++);
        using var hang = new ManualResetEventSlim();
        _ = _ui.BeginInvoke(() => hang.Wait());                  // UI thread stuck: no hub timer can fire
        try
        {
            var sw = Stopwatch.StartNew();
            using var resp = await Post(Event("PermissionRequest", PermissionExtra)).WaitAsync(TimeSpan.FromSeconds(15 + 5));
            Assert.Equal(HttpStatusCode.OK, resp.StatusCode);
            Assert.Equal("", await resp.Content.ReadAsStringAsync());   // empty = Claude Code's own terminal dialog
            Assert.True(sw.Elapsed >= TimeSpan.FromSeconds(15), $"cut the approval window short: {sw.ElapsedMilliseconds} ms");
        }
        finally { hang.Set(); }

        // the late UI work shows «waiting in the terminal», never buttons nobody is waiting for
        var state = await OnUi(() => _hub.Sessions.FirstOrDefault()?.State, s => s != null);
        Assert.Equal(AgentState.WaitingPermission, state);
        Assert.Equal(0, _ui.Invoke(() => raised));
    }

    [Fact]
    public async Task Hook_giving_up_releases_the_island_request()
    {
        var raised = NextPermission();
        using (var cts = new CancellationTokenSource())
        {
            var post = Post(Event("PermissionRequest", PermissionExtra));
            await raised.WaitAsync(TimeSpan.FromSeconds(5));
            _http.CancelPendingRequests();                 // curl killed by Claude Code's hook timeout / Esc
            await Assert.ThrowsAnyAsync<Exception>(() => post);
        }
        var pending = await OnUi(() => _hub.Sessions.FirstOrDefault()?.Pending, p => p == null);
        Assert.Null(pending);
    }

    [Fact]
    public async Task Wrong_token_is_403_and_garbage_is_400_with_empty_bodies()
    {
        using var forbidden = await Post(Event("Stop"), Url(token: "ffffffffffffffffffffffffffffffff"));
        Assert.Equal(HttpStatusCode.Forbidden, forbidden.StatusCode);
        Assert.Equal("", await forbidden.Content.ReadAsStringAsync());

        using var bad = await Post("{not json");
        Assert.Equal(HttpStatusCode.BadRequest, bad.StatusCode);
        Assert.Equal("", await bad.Content.ReadAsStringAsync());

        using var notFound = await Post("{}", $"http://127.0.0.1:{_port}/elsewhere");
        Assert.Equal(HttpStatusCode.NotFound, notFound.StatusCode);
        Assert.Empty(_ui.Invoke(() => _hub.Sessions));
    }

    [Fact]
    public async Task Show_settings_route_calls_back()
    {
        using var resp = await _http.PostAsync($"http://127.0.0.1:{_port}/di-hook/app/{Token}/show-settings", null);
        Assert.Equal(HttpStatusCode.OK, resp.StatusCode);
        Assert.Equal(1, await OnUi(() => _settingsShown, n => n > 0));
    }

    [Fact]
    public async Task Expect_100_continue_is_answered_so_curl_does_not_stall()
    {
        // curl sends «Expect: 100-continue» for bodies over 1 KB and would otherwise wait 1 s of its 2 s budget
        var body = Encoding.UTF8.GetBytes(Event("PostToolUse", ",\"tool_name\":\"Write\",\"tool_input\":{\"content\":\"" + new string('x', 4000) + "\"}"));
        using var tcp = new TcpClient();
        await tcp.ConnectAsync(IPAddress.Loopback, _port);
        var stream = tcp.GetStream();
        var head = $"POST /di-hook/claude/{Token} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {body.Length}\r\nExpect: 100-continue\r\n\r\n";
        await stream.WriteAsync(Encoding.ASCII.GetBytes(head));
        stream.ReadTimeout = 2000;
        var reader = new StreamReader(stream, Encoding.ASCII);
        Assert.Equal("HTTP/1.1 100 Continue", reader.ReadLine());
        await stream.WriteAsync(body);
        string? line;
        do line = reader.ReadLine(); while (line == "");
        Assert.Equal("HTTP/1.1 200 OK", line);
    }

    [Fact]
    public void Busy_port_makes_start_return_false()
    {
        var other = _ui.Invoke(() => new HookServer(_port, Token, _hub, () => _settings, _ui, () => { }));
        Assert.False(other.Start());
    }
}
