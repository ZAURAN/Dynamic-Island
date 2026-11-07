namespace DynamicIsland.Core.Chat;

/// <summary>What a CLI run reports, line by line (interfaces «Chat»).</summary>
public abstract record ChatEvent;
public sealed record ChatSessionStarted(string SessionId) : ChatEvent;
public sealed record ChatTextDelta(string Text) : ChatEvent;        // append
public sealed record ChatTextReplace(string Text) : ChatEvent;      // full text so far (when the CLI sends whole messages)
public sealed record ChatCompleted(string? FinalText) : ChatEvent;
public sealed record ChatFailed(string Message) : ChatEvent;        // Russian, user-facing
