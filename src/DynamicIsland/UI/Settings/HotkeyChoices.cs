using System.Windows.Input;

namespace DynamicIsland.UI.Settings;

public sealed record HotkeyChoice(string Id, ModifierKeys Modifiers, Key Key);

/// <summary>Who holds the chat hotkey right now: written by the chat feature, read by the settings window.</summary>
public sealed class ChatHotkeyState
{
    public HotkeyChoice? Active { get; private set; }
    public HashSet<string> Busy { get; } = new();
    public event Action? Changed;

    public void Set(HotkeyChoice? active) { Active = active; Changed?.Invoke(); }
}

/// <summary>D01: the offered chat combos, in fallback order.</summary>
public static class HotkeyChoices
{
    public static readonly IReadOnlyList<HotkeyChoice> All =
    [
        new("Ctrl+Alt+Space", ModifierKeys.Control | ModifierKeys.Alt, Key.Space),
        new("Ctrl+Shift+Space", ModifierKeys.Control | ModifierKeys.Shift, Key.Space),
        new("Alt+Shift+Space", ModifierKeys.Alt | ModifierKeys.Shift, Key.Space),
        new("Ctrl+Alt+I", ModifierKeys.Control | ModifierKeys.Alt, Key.I),
    ];

    public static HotkeyChoice Find(string? id) =>
        All.FirstOrDefault(c => string.Equals(c.Id, id, StringComparison.OrdinalIgnoreCase)) ?? All[0];

    /// <summary>The preferred combo first, then the others in <see cref="All"/> order.</summary>
    public static IReadOnlyList<HotkeyChoice> Order(string? preferredId)
    {
        var first = Find(preferredId);
        return [first, .. All.Where(c => c != first)];
    }

    /// <summary>Tries the candidates in order; the first that registers wins. Taken ones go to <paramref name="state"/>.Busy.</summary>
    public static HotkeyChoice? Claim(IEnumerable<HotkeyChoice> candidates, Func<HotkeyChoice, bool> tryRegister, ChatHotkeyState state)
    {
        foreach (var c in candidates)
        {
            if (tryRegister(c)) { state.Busy.Remove(c.Id); state.Set(c); return c; }
            state.Busy.Add(c.Id);
        }
        state.Set(null);
        return null;
    }
}
