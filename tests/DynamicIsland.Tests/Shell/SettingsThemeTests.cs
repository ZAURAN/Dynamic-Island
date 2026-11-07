using DynamicIsland.UI.Settings;
using Microsoft.Win32;

namespace DynamicIsland.Tests.Shell;

public sealed class SettingsThemeTests : IDisposable
{
    const string Root = @"Software\DynamicIsland.Tests";
    const string Key = Root + @"\Personalize";

    public SettingsThemeTests() => Registry.CurrentUser.DeleteSubKeyTree(Root, false);
    public void Dispose() => Registry.CurrentUser.DeleteSubKeyTree(Root, false);

    [Theory]
    [InlineData(0, false)]
    [InlineData(1, true)]
    public void Follows_AppsUseLightTheme(int value, bool light)
    {
        using (var k = Registry.CurrentUser.CreateSubKey(Key)) k.SetValue("AppsUseLightTheme", value, RegistryValueKind.DWord);
        Assert.Equal(light, SettingsTheme.AppsUseLightTheme(Key));
    }

    [Fact]
    public void A_missing_value_means_light()
    {
        Assert.True(SettingsTheme.AppsUseLightTheme(Key));
    }

    [Fact]
    public void Palettes_differ_and_dark_has_light_text_on_a_dark_card()
    {
        var l = SettingsPalette.For(true);
        var d = SettingsPalette.For(false);
        Assert.True(l.Card.R > 200 && l.Text.R < 60);
        Assert.True(d.Card.R < 80 && d.Text.R > 200);
    }
}
