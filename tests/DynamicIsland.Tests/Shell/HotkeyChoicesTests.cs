using System.Windows.Input;
using DynamicIsland.UI.Settings;

namespace DynamicIsland.Tests.Shell;

public sealed class HotkeyChoicesTests
{
    [Fact]
    public void The_offered_combos_are_the_four_from_D01_in_fallback_order()
    {
        Assert.Equal(new[] { "Ctrl+Alt+Space", "Ctrl+Shift+Space", "Alt+Shift+Space", "Ctrl+Alt+I" }, HotkeyChoices.All.Select(c => c.Id));
        var last = HotkeyChoices.All[3];
        Assert.Equal(ModifierKeys.Control | ModifierKeys.Alt, last.Modifiers);
        Assert.Equal(Key.I, last.Key);
    }

    [Fact]
    public void Unknown_or_missing_id_means_the_default()
    {
        Assert.Equal("Ctrl+Alt+Space", HotkeyChoices.Find(null).Id);
        Assert.Equal("Ctrl+Alt+Space", HotkeyChoices.Find("Win+Q").Id);
        Assert.Equal("Alt+Shift+Space", HotkeyChoices.Find("Alt+Shift+Space").Id);
    }

    [Fact]
    public void Order_puts_the_preferred_first_then_the_rest_as_listed()
    {
        Assert.Equal(new[] { "Alt+Shift+Space", "Ctrl+Alt+Space", "Ctrl+Shift+Space", "Ctrl+Alt+I" },
                     HotkeyChoices.Order("Alt+Shift+Space").Select(c => c.Id));
    }

    [Fact]
    public void Claim_skips_taken_combos_and_remembers_them()
    {
        var state = new ChatHotkeyState();
        var tried = new List<string>();
        var won = HotkeyChoices.Claim(HotkeyChoices.Order(null), c => { tried.Add(c.Id); return c.Id == "Alt+Shift+Space"; }, state);

        Assert.Equal("Alt+Shift+Space", won!.Id);
        Assert.Equal(new[] { "Ctrl+Alt+Space", "Ctrl+Shift+Space", "Alt+Shift+Space" }, tried);   // stops at the first free one
        Assert.Equal(new[] { "Ctrl+Alt+Space", "Ctrl+Shift+Space" }, state.Busy.OrderBy(x => x));
        Assert.Same(won, state.Active);
    }

    [Fact]
    public void Claim_with_everything_taken_gives_null_and_no_active_combo()
    {
        var state = new ChatHotkeyState();
        Assert.Null(HotkeyChoices.Claim(HotkeyChoices.All, _ => false, state));
        Assert.Null(state.Active);
        Assert.Equal(4, state.Busy.Count);
    }
}
