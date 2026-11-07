using System.IO;
using System.Windows.Threading;
using Microsoft.Win32;

namespace DynamicIsland.Platform;

/// <summary>
/// Is a microphone or camera in use right now: polls (0.5 Hz, only between Start and Stop) the per-app records in
/// HKCU\...\CapabilityAccessManager\ConsentStore\{microphone,webcam} (including NonPackaged). In use =
/// LastUsedTimeStart &gt; 0 and LastUsedTimeStop == 0. Read-only. <see cref="Changed"/> fires on the first poll after
/// Start (baseline) and then whenever the state or the app changes. UI thread only.
/// </summary>
public sealed class PrivacyService
{
    const string StoreKey = @"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\";

    readonly DispatcherTimer _timer;
    (bool Mic, bool Cam, string? App)? _last;

    public PrivacyService(Dispatcher ui)
    {
        _timer = new DispatcherTimer(TimeSpan.FromSeconds(2), DispatcherPriority.Background, (_, _) => Poll(), ui) { IsEnabled = false };
    }

    public event Action<bool /*micInUse*/, bool /*camInUse*/, string? /*appName*/>? Changed;

    public bool IsRunning => _timer.IsEnabled;

    public void Start()
    {
        if (_timer.IsEnabled) return;
        _last = null;
        Poll();
        _timer.Start();
    }

    public void Stop() => _timer.Stop();

    void Poll()
    {
        try
        {
            var (mic, cam, app) = Read();
            var now = (mic, cam, app);
            if (_last == now) return;
            _last = now;
            Changed?.Invoke(mic, cam, app);
        }
        catch (Exception ex) { Log.Error(ex, "privacy poll"); }
    }

    /// <summary>One read of the registry (also used for live checks).</summary>
    public static (bool Mic, bool Cam, string? App) Read()
    {
        var (mic, micApp) = FindActive(Entries("microphone"));
        var (cam, camApp) = FindActive(Entries("webcam"));
        return (mic, cam, micApp ?? camApp);
    }

    /// <summary>First record that is in use (started, not stopped) → its app name.</summary>
    public static (bool InUse, string? App) FindActive(IEnumerable<(string Key, long Start, long Stop)> entries)
    {
        foreach (var (key, start, stop) in entries)
            if (start > 0 && stop == 0) return (true, AppNameFromKey(key));
        return (false, null);
    }

    /// <summary>«C:#Program Files#…#chrome.exe» → «Chrome»; «Microsoft.WindowsCamera_8wekyb3d8bbwe» → «WindowsCamera».</summary>
    public static string AppNameFromKey(string key)
    {
        string name = key.Contains('#')
            ? Path.GetFileNameWithoutExtension(key.Replace('#', '\\'))
            : key.Split('_')[0].Split('.')[^1];
        return name.Length > 0 && char.IsLower(name[0]) ? char.ToUpperInvariant(name[0]) + name[1..] : name;
    }

    static IEnumerable<(string Key, long Start, long Stop)> Entries(string capability)
    {
        using var root = Registry.CurrentUser.OpenSubKey(StoreKey + capability);
        if (root == null) yield break;
        foreach (var name in root.GetSubKeyNames())
        {
            if (name == "NonPackaged")
            {
                using var np = root.OpenSubKey(name);
                if (np == null) continue;
                foreach (var sub in np.GetSubKeyNames())
                    if (Record(np, sub) is { } r) yield return r;
            }
            else if (Record(root, name) is { } r) yield return r;
        }
    }

    static (string, long, long)? Record(RegistryKey parent, string name)
    {
        using var k = parent.OpenSubKey(name);
        if (k == null) return null;
        return (name, k.GetValue("LastUsedTimeStart") is long s ? s : 0, k.GetValue("LastUsedTimeStop") is long e ? e : 0);
    }
}
