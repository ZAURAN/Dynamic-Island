using System.Windows.Threading;
using DynamicIsland.Core.Chat;
using DynamicIsland.Core.Settings;
using DynamicIsland.Platform;

namespace DynamicIsland.Features.Chat;

/// <summary>
/// The «Спросить» page state: one conversation per CLI, the draft, the running turn. Views are rebuilt from it.
/// UI thread only; runner events are marshalled here.
/// </summary>
sealed class ChatViewModel
{
    public const double EmptyPageHeight = 128, FullPageHeight = 320;

    readonly ChatRunner _runner;
    readonly Dispatcher _ui;
    readonly Dictionary<ChatProvider, ChatSession> _sessions = new() { [ChatProvider.Claude] = new(), [ChatProvider.Codex] = new() };
    CancellationTokenSource? _cts;
    object? _run;                 // identity of the turn whose events are still wanted
    bool _renderPosted;

    public ChatViewModel(ChatRunner runner, Dispatcher ui, ChatProvider provider)
    {
        _runner = runner;
        _ui = ui;
        Provider = provider;
    }

    public event Action? Changed;
    public event Action? FocusRequested;

    public ChatProvider Provider { get; private set; }
    public ChatSession Session => _sessions[Provider];
    public string Draft { get; set; } = "";
    public bool FocusPending { get; set; }
    public bool IsAvailable => _runner.IsAvailable(Provider);
    public string ProviderName => Provider == ChatProvider.Claude ? "Claude Code" : "Codex";
    public double PageHeight => Session.Messages.Count == 0 ? EmptyPageHeight : FullPageHeight;

    public void RequestFocus()
    {
        FocusPending = true;
        FocusRequested?.Invoke();
    }

    public void SelectProvider(ChatProvider p)
    {
        if (p != Provider && !Session.IsBusy) Provider = p;
        Changed?.Invoke();
    }

    public async void Send()
    {
        var question = Draft.Trim();
        var session = Session;
        if (question.Length == 0 || session.IsBusy) return;
        var provider = Provider;
        Draft = "";
        var resume = session.Begin(question);
        var run = new object();
        var cts = new CancellationTokenSource();
        _run = run;
        _cts = cts;
        Changed?.Invoke();
        try
        {
            await _runner.RunAsync(provider, question, resume, e => _ui.InvokeAsync(() => OnEvent(run, session, e)), cts.Token);
        }
        catch (Exception ex)
        {
            Log.Error(ex, "chat run");
            OnEvent(run, session, new ChatFailed("Не удалось получить ответ: " + ex.Message));
        }
        // Events posted by the runner are already ahead of this continuation in the dispatcher queue.
        if (_run == run)
        {
            if (session.IsBusy) Restore(session.Apply(new ChatCompleted(null)));
            _run = null;
            _cts = null;
            Changed?.Invoke();
        }
        cts.Dispose();
    }

    /// <summary>«Стоп»: kills the CLI tree; what was printed stays.</summary>
    public void Stop()
    {
        if (!Session.IsBusy) return;
        _run = null;
        try { _cts?.Cancel(); } catch (ObjectDisposedException) { }
        _cts = null;
        Restore(Session.Stop());
        Changed?.Invoke();
    }

    public void NewChat()
    {
        Stop();
        Session.Reset();
        Changed?.Invoke();
    }

    /// <summary>Demo «chat»: a question and an answer with a code block (no CLI is run).</summary>
    public void LoadDemo()
    {
        var s = _sessions[ChatProvider.Claude];
        Provider = ChatProvider.Claude;
        s.Reset();
        s.Begin("Как развернуть строку в C#?");
        s.Apply(new ChatSessionStarted("demo"));
        s.Apply(new ChatTextDelta(
            "Проще всего — через массив символов:\n\n" +
            "```csharp\nvar s = \"остров\";\nvar r = new string(s.Reverse().ToArray());\nConsole.WriteLine(r); // вортсо\n```\n\n" +
            "Если в строке есть эмодзи, идите по `StringInfo` — так **не разорвутся** суррогатные пары."));
        s.Apply(new ChatCompleted(null));
        Draft = "";
        Changed?.Invoke();
    }

    void OnEvent(object run, ChatSession session, ChatEvent e)
    {
        if (_run != run) return;              // stopped or replaced: ignore the stragglers
        Restore(session.Apply(e));
        if (_renderPosted) return;            // deltas arrive fast: one view rebuild per dispatcher pass
        _renderPosted = true;
        _ui.BeginInvoke(DispatcherPriority.Background, () => { _renderPosted = false; Changed?.Invoke(); });
    }

    void Restore(string? question)
    {
        if (question != null && Draft.Trim().Length == 0) Draft = question;
    }
}
