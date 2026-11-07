using System.Windows.Input;
using DynamicIsland.Platform;

namespace DynamicIsland.Tests.Chat;

public sealed class HotkeyServiceTests
{
    // An obscure combo nobody uses, held for milliseconds.
    const ModifierKeys Mods = ModifierKeys.Control | ModifierKeys.Alt | ModifierKeys.Shift;
    const Key K = Key.F13;

    [Fact]
    public void A_taken_combo_is_refused_and_flagged_until_it_is_released()
    {
        Sta(() =>
        {
            using var owner = new HotkeyService();
            using var second = new HotkeyService();
            Assert.True(owner.Register(Mods, K, () => { }));
            Assert.False(second.Register(Mods, K, () => { }));
            Assert.True(second.IsTaken(Mods, K));
            Assert.False(owner.IsTaken(Mods, K));

            owner.Unregister(Mods, K);
            Assert.True(second.Register(Mods, K, () => { }));
            Assert.False(second.IsTaken(Mods, K));
        });
    }

    static void Sta(Action body)
    {
        Exception? error = null;
        var t = new Thread(() => { try { body(); } catch (Exception ex) { error = ex; } });
        t.SetApartmentState(ApartmentState.STA);
        t.Start();
        t.Join();
        if (error != null) throw new Xunit.Sdk.XunitException(error.ToString());
    }
}
