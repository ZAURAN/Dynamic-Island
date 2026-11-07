namespace DynamicIsland.Core.Media;

/// <summary>SMTC source app id (AUMID or exe name) → name for the player chips.</summary>
public static class AppNames
{
    // First match wins (case-insensitive substring), so specific needles go before general ones.
    static readonly (string Needle, string Name)[] Known =
    [
        ("spotify", "Spotify"),
        ("yandex.music", "Яндекс Музыка"), ("yandexmusic", "Яндекс Музыка"), ("yandex.desktop.music", "Яндекс Музыка"),
        ("yandex", "Яндекс Браузер"),
        ("applemusic", "Apple Music"), ("itunes", "iTunes"),
        ("zunemusic", "Медиаплеер"), ("zunevideo", "Кино и ТВ"), ("wmplayer", "Windows Media Player"),
        ("youtube-music", "YouTube Music"), ("youtubemusic", "YouTube Music"),
        ("msedge", "Edge"), ("chrome", "Chrome"), ("firefox", "Firefox"), ("308046b0af4a39cb", "Firefox"),
        ("opera", "Opera"), ("brave", "Brave"), ("vivaldi", "Vivaldi"),
        ("vlc", "VLC"), ("aimp", "AIMP"), ("foobar2000", "foobar2000"), ("musicbee", "MusicBee"),
        ("telegram", "Telegram"), ("discord", "Discord"), ("deezer", "Deezer"), ("tidal", "TIDAL"),
        ("amazonmusic", "Amazon Music"), ("soundcloud", "SoundCloud"),
    ];

    public static string Friendly(string sourceAppUserModelId)
    {
        var id = sourceAppUserModelId?.Trim() ?? "";
        if (id.Length == 0) return "Плеер";
        foreach (var (needle, name) in Known)
            if (id.Contains(needle, StringComparison.OrdinalIgnoreCase)) return name;

        int bang = id.IndexOf('!');
        if (bang > 0)
        {
            // Packaged app "Publisher.Name_hash!App" → "Name".
            var family = id[..bang];
            int us = family.IndexOf('_');
            if (us > 0) family = family[..us];
            return family[(family.LastIndexOf('.') + 1)..];
        }
        var file = id[(id.LastIndexOfAny(['\\', '/']) + 1)..];
        return file.EndsWith(".exe", StringComparison.OrdinalIgnoreCase) ? file[..^4] : file;
    }
}
