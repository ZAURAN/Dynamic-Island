using System.IO;
using System.Net;
using System.Net.Sockets;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Windows.Threading;
using DynamicIsland.Core.Agents;
using DynamicIsland.Core.Settings;

namespace DynamicIsland.Platform;

/// <summary>
/// Local receiver for agent hooks: <c>127.0.0.1:port</c>, minimal HTTP/1.1, one request per connection.
/// <c>POST /di-hook/claude|codex/&lt;token&gt;</c> — hook payload; <c>POST /di-hook/app/&lt;token&gt;/show-settings</c>.
/// Every non-decision answer has an empty body (hook stdout of some events becomes agent context).
/// Requests run on worker threads; the hub is touched only through the Dispatcher. Never throws to its loop.
/// </summary>
public sealed class HookServer
{
    const int MaxBody = 1024 * 1024, MaxHead = 16 * 1024;
    static readonly TimeSpan ReadLimit = TimeSpan.FromSeconds(10);
    static readonly TimeSpan UiGrace = TimeSpan.FromSeconds(3);   // past ApprovalTimeoutSec, if the UI thread is stuck

    readonly int _port;
    readonly byte[] _token;
    readonly AgentHub _hub;
    readonly Func<AppSettings> _settings;
    readonly Dispatcher _ui;
    readonly Action _showSettings;
    TcpListener? _listener;
    CancellationTokenSource? _stop;

    public HookServer(int port, string token, AgentHub hub, Func<AppSettings> settings, Dispatcher ui, Action showSettings)
    {
        _port = port;
        _token = Encoding.ASCII.GetBytes(token);
        _hub = hub;
        _settings = settings;
        _ui = ui;
        _showSettings = showSettings;
    }

    /// <summary>Asked on the UI thread for each PermissionRequest: can the user see the island right now? Else → terminal.</summary>
    public Func<bool> CanShowPermission { get; set; } = () => true;

    public int Port => _port;

    /// <summary>false if the port is taken (logged); the island then runs without agents.</summary>
    public bool Start()
    {
        if (_listener != null) return true;
        var listener = new TcpListener(IPAddress.Loopback, _port);
        try { listener.Start(); }
        catch (SocketException ex)
        {
            Log.Warn(ex, $"hook server: port {_port} is busy — agent hooks won't reach the island");
            return false;
        }
        _listener = listener;
        _stop = new CancellationTokenSource();
        _ = AcceptLoop(listener, _stop.Token);
        Log.Info($"hook server listening on 127.0.0.1:{_port}");
        return true;
    }

    public void Stop()
    {
        _stop?.Cancel();
        _listener?.Stop();
        _listener = null;
    }

    async Task AcceptLoop(TcpListener listener, CancellationToken ct)
    {
        while (!ct.IsCancellationRequested)
        {
            TcpClient client;
            try { client = await listener.AcceptTcpClientAsync(ct); }
            catch (Exception) when (ct.IsCancellationRequested) { return; }
            catch (ObjectDisposedException) { return; }
            catch (Exception ex) { Log.Warn(ex, "hook server accept"); continue; }
            _ = Task.Run(() => Serve(client, ct));
        }
    }

    // ───────────────────────────── one request ─────────────────────────────

    enum Route { None, Claude, Codex, ShowSettings }

    async Task Serve(TcpClient client, CancellationToken ct)
    {
        using (client)
        {
            try
            {
                var stream = client.GetStream();
                using var read = CancellationTokenSource.CreateLinkedTokenSource(ct);
                read.CancelAfter(ReadLimit);
                var (status, body) = await Handle(stream, read.Token, ct);
                await Respond(stream, status, body, ct);
            }
            catch (Exception ex) when (ex is IOException or SocketException or OperationCanceledException or ObjectDisposedException)
            {
                // client went away / too slow — nothing to answer
            }
            catch (Exception ex) { Log.Error(ex, "hook server request"); }
        }
    }

    async Task<(int Status, string Body)> Handle(NetworkStream stream, CancellationToken read, CancellationToken stop)
    {
        // head
        var buffer = new byte[8192];
        var head = new MemoryStream();
        int headEnd;
        while ((headEnd = IndexOfBlankLine(head)) < 0)
        {
            if (head.Length > MaxHead) return (431, "");
            int n = await stream.ReadAsync(buffer, read);
            if (n == 0) throw new IOException("closed before the request head");
            head.Write(buffer, 0, n);
        }
        var all = head.ToArray();
        var lines = Encoding.ASCII.GetString(all, 0, headEnd).Split("\r\n");
        var start = lines[0].Split(' ');
        if (start.Length != 3 || !start[2].StartsWith("HTTP/1.", StringComparison.Ordinal)) return (400, "");
        long length = 0;
        bool expect100 = false, chunked = false;
        foreach (var line in lines.Skip(1))
        {
            int colon = line.IndexOf(':');
            if (colon <= 0) continue;
            var name = line[..colon].Trim();
            var value = line[(colon + 1)..].Trim();
            if (name.Equals("Content-Length", StringComparison.OrdinalIgnoreCase) && !long.TryParse(value, out length)) return (400, "");
            if (name.Equals("Expect", StringComparison.OrdinalIgnoreCase)) expect100 = value.Equals("100-continue", StringComparison.OrdinalIgnoreCase);
            if (name.Equals("Transfer-Encoding", StringComparison.OrdinalIgnoreCase)) chunked = true;
        }
        if (chunked || length < 0) return (400, "");
        if (length > MaxBody) return (413, "");

        var (route, status) = Resolve(start[0], start[1]);
        if (status != 200 && expect100) return (status, "");          // final answer instead of «go on»; body never sent
        if (expect100) await stream.WriteAsync("HTTP/1.1 100 Continue\r\n\r\n"u8.ToArray(), read);

        // body (part of it may have come with the head)
        var body = new byte[length];
        int have = Math.Min(all.Length - (headEnd + 4), (int)length);
        Array.Copy(all, headEnd + 4, body, 0, have);
        while (have < length)
        {
            int n = await stream.ReadAsync(body.AsMemory(have), read);
            if (n == 0) throw new IOException("closed before the request body");
            have += n;
        }
        if (status != 200) return (status, "");

        if (route == Route.ShowSettings)
        {
            _ = _ui.InvokeAsync(() => { try { _showSettings(); } catch (Exception ex) { Log.Error(ex, "show-settings"); } });
            return (200, "");
        }
        return await Hook(route == Route.Codex ? AgentProvider.Codex : AgentProvider.Claude, body, stream, stop);
    }

    async Task<(int, string)> Hook(AgentProvider provider, byte[] body, NetworkStream stream, CancellationToken stop)
    {
        AgentEvent? e;
        try
        {
            using var doc = JsonDocument.Parse(body);
            if (doc.RootElement.ValueKind != JsonValueKind.Object) return (400, "");
            e = HookPayloadMapper.Map(provider, doc.RootElement, DateTimeOffset.Now);
        }
        catch (JsonException) { return (400, ""); }
        if (e == null) return (200, "");
        if (e.Kind is not (AgentEventKind.ToolStarted or AgentEventKind.ToolFinished))
            Log.Info($"hook {provider} {e.Kind} session={Short(e.SessionId)}");

        if (e.Kind != AgentEventKind.PermissionRequested)
        {
            _ = _ui.InvokeAsync(() => _hub.Apply(e));     // queued before we answer: the hub sees events in arrival order
            return (200, "");
        }

        // The hook gives up (Claude Code timeout, Esc) by closing the connection: then stop asking in the island.
        using var gone = CancellationTokenSource.CreateLinkedTokenSource(stop);
        _ = WatchClose(stream, gone);
        var p = new AgentPermission(Guid.NewGuid().ToString("N"), provider, e.SessionId, e.ToolName ?? "", e.Action ?? e.ToolName ?? "", e.At, e.Cwd);
        var s = _settings();
        var timeout = TimeSpan.FromSeconds(Math.Clamp(s.ApprovalTimeoutSec, 15, 300));
        var token = gone.Token;                          // read here: the lambda may run after «gone» is disposed
        var ask = _ui.InvokeAsync(() =>
        {
            if (!s.ApprovalsInIsland || !CanShow() || token.IsCancellationRequested)   // cancelled = answered already
            {
                _hub.Apply(e);                           // shown as «waiting in the terminal»
                return Task.FromResult(PermissionDecision.Terminal);
            }
            return _hub.RequestPermissionAsync(p, timeout, token);
        }).Task.Unwrap();
        PermissionDecision decision;
        // The hub's timer runs on the UI thread; if that thread hangs, this limit still answers «terminal» in time.
        try { decision = await ask.WaitAsync(timeout + UiGrace, stop); }
        catch (TimeoutException)
        {
            decision = PermissionDecision.Terminal;
            Log.Warn($"permission {provider}: UI thread did not answer in {(timeout + UiGrace).TotalSeconds:0} s — terminal");
        }
        gone.Cancel();                                   // stops the close watcher and a request still open in the hub
        Log.Info($"permission {provider} {p.ToolName} → {decision}");
        return (200, HookPayloadMapper.PermissionResponse(decision));
    }

    bool CanShow()
    {
        try { return CanShowPermission(); }
        catch (Exception ex) { Log.Error(ex, "CanShowPermission"); return false; }
    }

    static async Task WatchClose(NetworkStream stream, CancellationTokenSource gone)
    {
        try { await stream.ReadAsync(new byte[1], gone.Token); }   // 0 bytes / error = the client closed
        catch (Exception) { }
        try { gone.Cancel(); } catch (ObjectDisposedException) { }
    }

    (Route, int) Resolve(string method, string target)
    {
        int q = target.IndexOf('?');
        var parts = (q >= 0 ? target[..q] : target).Split('/');
        // "", "di-hook", kind, token[, action]
        if (parts.Length < 4 || parts[0] != "" || parts[1] != "di-hook") return (Route.None, 404);
        var route = (parts[2], parts.Length) switch
        {
            ("claude", 4) => Route.Claude,
            ("codex", 4) => Route.Codex,
            ("app", 5) when parts[4] == "show-settings" => Route.ShowSettings,
            _ => Route.None,
        };
        if (route == Route.None) return (route, 404);
        if (!CryptographicOperations.FixedTimeEquals(Encoding.ASCII.GetBytes(parts[3]), _token)) return (route, 403);
        if (method != "POST") return (route, 405);
        return (route, 200);
    }

    static async Task Respond(NetworkStream stream, int status, string body, CancellationToken ct)
    {
        var payload = Encoding.UTF8.GetBytes(body);
        var reason = status switch
        {
            200 => "OK", 400 => "Bad Request", 403 => "Forbidden", 404 => "Not Found", 405 => "Method Not Allowed",
            413 => "Payload Too Large", 431 => "Request Header Fields Too Large", _ => "Error",
        };
        var type = payload.Length > 0 ? "Content-Type: application/json; charset=utf-8\r\n" : "";
        var head = Encoding.ASCII.GetBytes($"HTTP/1.1 {status} {reason}\r\n{type}Content-Length: {payload.Length}\r\nConnection: close\r\n\r\n");
        await stream.WriteAsync(head, ct);
        if (payload.Length > 0) await stream.WriteAsync(payload, ct);
        await stream.FlushAsync(ct);
    }

    static int IndexOfBlankLine(MemoryStream ms)
    {
        var span = ms.GetBuffer().AsSpan(0, (int)ms.Length);
        return span.IndexOf("\r\n\r\n"u8);
    }

    static string Short(string id) => id.Length > 8 ? id[..8] : id;
}
