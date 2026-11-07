using System.IO;
using System.Security.Cryptography;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace DynamicIsland.Core.Settings;

/// <summary>
/// <c>settings.json</c> (System.Text.Json, camelCase, string enums, indented). Missing → defaults;
/// corrupt → renamed to <c>*.broken-&lt;ts&gt;</c> and defaults; unknown fields ignored; atomic writes.
/// Not thread-safe — use from the UI thread.
/// </summary>
public sealed class SettingsStore
{
    static readonly JsonSerializerOptions Json = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.CamelCase,
        PropertyNameCaseInsensitive = true,
        WriteIndented = true,
        Converters = { new JsonStringEnumConverter() },
    };

    public SettingsStore(string filePath) => FilePath = filePath;

    public string FilePath { get; }

    /// <summary>Raised after <see cref="Save"/> with the saved instance.</summary>
    public event Action<AppSettings>? Changed;

    public AppSettings Load()
    {
        AppSettings s;
        bool persist = true;
        try
        {
            s = File.Exists(FilePath)
                ? JsonSerializer.Deserialize<AppSettings>(File.ReadAllText(FilePath), Json) ?? throw new JsonException("null")
                : new AppSettings();
        }
        catch (JsonException)
        {
            MoveAside();
            s = new AppSettings();
        }
        catch (IOException)
        {
            s = new AppSettings();      // locked/unreadable — don't overwrite what we couldn't read
            persist = false;
        }

        bool generated = false;
        if (!IsToken(s.HookToken))
        {
            s.HookToken = Convert.ToHexString(RandomNumberGenerator.GetBytes(16)).ToLowerInvariant();
            generated = true;
        }
        Normalize(s);
        if (generated && persist) Write(s);
        return s;
    }

    /// <summary>Atomic: temp file in the same folder, then move over the old one.</summary>
    public void Save(AppSettings s)
    {
        Normalize(s);
        Write(s);
        Changed?.Invoke(s);
    }

    void Write(AppSettings s)
    {
        var dir = Path.GetDirectoryName(Path.GetFullPath(FilePath))!;
        Directory.CreateDirectory(dir);
        var tmp = FilePath + ".tmp";
        File.WriteAllText(tmp, JsonSerializer.Serialize(s, Json));
        File.Move(tmp, FilePath, overwrite: true);
    }

    void MoveAside()
    {
        try
        {
            var target = FilePath + ".broken-" + DateTime.Now.ToString("yyyyMMdd-HHmmss");
            if (File.Exists(target)) target += "-" + Guid.NewGuid().ToString("N")[..6];
            File.Move(FilePath, target);
        }
        catch (IOException) { /* best effort — defaults load anyway */ }
    }

    static void Normalize(AppSettings s)
    {
        s.Features ??= new FeatureToggles();
        s.ApprovalTimeoutSec = Math.Clamp(s.ApprovalTimeoutSec, 15, 300);
        if (s.HookPort is < 1024 or > 65535) s.HookPort = 47823;
    }

    static bool IsToken(string? t) => t is { Length: 32 } && t.All(Uri.IsHexDigit);
}
