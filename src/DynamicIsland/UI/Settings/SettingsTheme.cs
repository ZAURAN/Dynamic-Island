using System.Windows.Media;
using Microsoft.Win32;

namespace DynamicIsland.UI.Settings;

/// <summary>Colors of the settings window: macOS «Системные настройки» grouped look, light and dark.</summary>
public sealed record SettingsPalette(Color Window, Color Card, Color Text, Color TextSecondary, Color Separator,
                                     Color ControlFill, Color Thumb, Color Accent, Color Danger)
{
    public static readonly SettingsPalette Light = new(
        Color.FromRgb(0xF2, 0xF2, 0xF7), Colors.White, Colors.Black, Color.FromArgb(0x99, 0x3C, 0x3C, 0x43),
        Color.FromArgb(0x4A, 0x3C, 0x3C, 0x43), Color.FromArgb(0x1F, 0x76, 0x76, 0x80), Colors.White,
        Color.FromRgb(0x00, 0x7A, 0xFF), Color.FromRgb(0xFF, 0x3B, 0x30));

    public static readonly SettingsPalette Dark = new(
        Color.FromRgb(0x1C, 0x1C, 0x1E), Color.FromRgb(0x2C, 0x2C, 0x2E), Colors.White, Color.FromArgb(0x99, 0xEB, 0xEB, 0xF5),
        Color.FromArgb(0xA6, 0x54, 0x54, 0x58), Color.FromArgb(0x3D, 0x76, 0x76, 0x80), Color.FromRgb(0x63, 0x63, 0x66),
        Color.FromRgb(0x0A, 0x84, 0xFF), Color.FromRgb(0xFF, 0x45, 0x3A));

    public static SettingsPalette For(bool light) => light ? Light : Dark;
}

public static class SettingsTheme
{
    public const string PersonalizeKey = @"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

    /// <summary><c>AppsUseLightTheme</c>: 0 → dark, anything else or missing → light. The key path is injectable for tests.</summary>
    public static bool AppsUseLightTheme(string keyPath = PersonalizeKey)
    {
        try
        {
            using var key = Registry.CurrentUser.OpenSubKey(keyPath);
            return key?.GetValue("AppsUseLightTheme") is not int v || v != 0;
        }
        catch { return true; }
    }
}
