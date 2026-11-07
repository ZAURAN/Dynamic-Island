using System.Globalization;
using System.Runtime.InteropServices;
using System.Windows.Threading;

namespace DynamicIsland.Platform;

/// <summary>
/// Input language of the foreground window and the Caps Lock toggle, polled at 4 Hz — only between
/// <see cref="Start"/> and <see cref="Stop"/>. The first poll after Start is a silent baseline. UI thread only.
/// Read-only: never changes the layout or the key state.
/// </summary>
public sealed class KeyboardService
{
    const int VK_CAPITAL = 0x14;

    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] static extern IntPtr GetKeyboardLayout(uint threadId);
    [DllImport("user32.dll")] static extern short GetKeyState(int vKey);

    readonly DispatcherTimer _timer;
    int _langId = -1;
    bool? _caps;

    public KeyboardService(Dispatcher ui)
    {
        _timer = new DispatcherTimer(TimeSpan.FromMilliseconds(250), DispatcherPriority.Background, (_, _) => Poll(), ui) { IsEnabled = false };
    }

    public event Action<string /*RU, EN…*/, string /*name*/>? LayoutChanged;
    public event Action<bool>? CapsLockChanged;

    public bool IsRunning => _timer.IsEnabled;

    public void Start()
    {
        if (_timer.IsEnabled) return;
        _langId = -1;
        _caps = null;
        Poll();
        _timer.Start();
    }

    public void Stop() => _timer.Stop();

    void Poll()
    {
        try
        {
            bool caps = (GetKeyState(VK_CAPITAL) & 1) != 0;
            if (_caps is { } was && was != caps) CapsLockChanged?.Invoke(caps);
            _caps = caps;

            int lang = ForegroundLangId();
            if (lang == 0) return;                       // no foreground window: keep the last known layout
            bool changed = _langId != -1 && _langId != lang;
            _langId = lang;
            if (changed)
            {
                var (code, name) = DescribeLayout(lang);
                LayoutChanged?.Invoke(code, name);
            }
        }
        catch (Exception ex) { Log.Error(ex, "keyboard poll"); }
    }

    static int ForegroundLangId()
    {
        var hwnd = GetForegroundWindow();
        if (hwnd == IntPtr.Zero) return 0;
        uint tid = GetWindowThreadProcessId(hwnd, out _);
        return (int)((long)GetKeyboardLayout(tid) & 0xFFFF);
    }

    /// <summary>«RU» + «Русская», «EN» + «English»; other languages: ISO code + native language name.</summary>
    public static (string Code, string Name) DescribeLayout(int langId)
    {
        try
        {
            var culture = new CultureInfo(langId);
            string code = culture.TwoLetterISOLanguageName.ToUpperInvariant();
            string name = code switch
            {
                "RU" => "Русская",
                "EN" => "English",
                _ => Capitalize(culture.NativeName.Split(' ')[0]),
            };
            return (code, name);
        }
        catch (CultureNotFoundException)
        {
            return (langId.ToString("X4"), "Раскладка");
        }
    }

    static string Capitalize(string s) => s.Length == 0 ? s : char.ToUpperInvariant(s[0]) + s[1..];
}
