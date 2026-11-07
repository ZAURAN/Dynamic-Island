using System.IO;
using Microsoft.Win32;

namespace DynamicIsland.Platform;

/// <summary>
/// Run-key autostart: value «DynamicIsland» = <c>"&lt;exe&gt;" --autostart</c> under HKCU. The key path is injected so
/// tests use <c>Software\DynamicIsland.Tests\Run</c>; sandboxed runs get no service at all (<see cref="For"/>).
/// </summary>
public sealed class AutostartService
{
    public const string ValueName = "DynamicIsland";
    public const string RealRunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";

    readonly string _keyPath;

    public AutostartService(string runKeyPath = RealRunKey) => _keyPath = runKeyPath;

    /// <summary>null for <c>--demo</c>/<c>--data-dir</c>: a sandboxed run never touches the real Run key.</summary>
    public static AutostartService? For(AppPaths paths) => paths.IsSandboxed ? null : new AutostartService();

    public static string CommandFor(string exePath) => $"\"{exePath}\" --autostart";

    public bool IsEnabled() => Current() != null;

    public string? Current()
    {
        using var key = Registry.CurrentUser.OpenSubKey(_keyPath);
        return key?.GetValue(ValueName) as string;
    }

    public void Enable(string exePath)
    {
        // Safety net: only the app itself registers autostart — never testhost.exe, dotnet.exe or any other host.
        if (!string.Equals(Path.GetFileName(exePath), "DynamicIsland.exe", StringComparison.OrdinalIgnoreCase))
        {
            Log.Warn("autostart refused for " + exePath);
            return;
        }
        using var key = Registry.CurrentUser.CreateSubKey(_keyPath);
        key.SetValue(ValueName, CommandFor(exePath), RegistryValueKind.String);
    }

    public void Disable()
    {
        using var key = Registry.CurrentUser.OpenSubKey(_keyPath, writable: true);
        key?.DeleteValue(ValueName, throwOnMissingValue: false);
    }

    /// <summary>Makes the Run key match the setting; failures are logged, never thrown (rule 6). No-op without a service.</summary>
    public static void Apply(AutostartService? service, bool want, string exePath)
    {
        if (service == null) return;
        try
        {
            if (want) service.Enable(exePath);
            else service.Disable();
        }
        catch (Exception ex) { Log.Error(ex, "autostart"); }
    }
}
