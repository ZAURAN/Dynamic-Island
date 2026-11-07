using DynamicIsland.Core.Media;

namespace DynamicIsland.Tests.Media;

public sealed class AppNamesTests
{
    [Theory]
    [InlineData("Spotify.exe", "Spotify")]
    [InlineData("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "Spotify")]
    [InlineData("Chrome", "Chrome")]
    [InlineData("chrome.exe", "Chrome")]
    [InlineData("MSEdge", "Edge")]
    [InlineData("308046B0AF4A39CB", "Firefox")]
    [InlineData("firefox.exe", "Firefox")]
    [InlineData("A025C540.Yandex.Music_vfvw9svesycw6!App", "Яндекс Музыка")]
    [InlineData("AppleInc.AppleMusicWin_nzyj5cx40ttqa!App", "Apple Music")]
    [InlineData("vlc.exe", "VLC")]
    [InlineData("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic", "Медиаплеер")]
    public void Known_players_get_friendly_names(string aumid, string expected) =>
        Assert.Equal(expected, AppNames.Friendly(aumid));

    [Theory]
    [InlineData(@"C:\Apps\Some Tool\MyPlayer.exe", "MyPlayer")]
    [InlineData("someplayer.exe", "someplayer")]
    [InlineData("Contoso.CoolPlayer_abc123xyz!App", "CoolPlayer")]
    public void Unknown_apps_fall_back_to_the_exe_or_package_name(string aumid, string expected) =>
        Assert.Equal(expected, AppNames.Friendly(aumid));

    [Fact]
    public void Empty_id_gets_a_generic_name() => Assert.Equal("Плеер", AppNames.Friendly(""));
}
