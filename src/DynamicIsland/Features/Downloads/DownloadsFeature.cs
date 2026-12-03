using System.IO;
using System.Windows;
using DynamicIsland.Core.Island;
using DynamicIsland.Features.Battery;
using DynamicIsland.UI;
using DynamicIsland.UI.Composition;
using Microsoft.Win32;

namespace DynamicIsland.Features.Downloads;

public sealed class DownloadsModule : IFeatureModule
{
    public int Order => 105;
    public IIslandFeature Create(FeatureContext ctx) => new DownloadsFeature(ctx);
}

/// <summary>Which names in the Downloads folder are finished files, not a browser's partial download.</summary>
public static class DownloadNames
{
    static readonly string[] Partial = [".crdownload", ".part", ".partial", ".download", ".tmp", ".opdownload"];

    public static bool IsFinished(string name) =>
        !string.IsNullOrWhiteSpace(name)
        && !name.StartsWith('.') && !name.StartsWith("~$")
        && !name.Equals("desktop.ini", StringComparison.OrdinalIgnoreCase)
        && !Partial.Any(e => name.EndsWith(e, StringComparison.OrdinalIgnoreCase));
}

/// <summary>HUD only: «Загрузка завершена · имя файла» when a finished file lands in the Downloads folder.</summary>
public sealed class DownloadsFeature(FeatureContext ctx) : IIslandFeature
{
    const string PeekKey = "download";
    FileSystemWatcher? _watcher;

    public ActivityKind Kind => ActivityKind.Downloads;
    public string Title => "Загрузки";
    public string Glyph => "";
    public bool HasExpandedPage => false;
    public double CompactContentWidth => 300;
    public double ExpandedPageHeight => 0;
    public FrameworkElement CreateCompactLeft() => ExtrasUi.Empty();
    public FrameworkElement CreateCompactRight() => ExtrasUi.Empty();
    public FrameworkElement? CreateExpandedPage() => null;
    public FrameworkElement CreateBubbleIcon() => ExtrasUi.GlyphText(Glyph, 15, ExtrasUi.Res("BlueBrush"));

    public FrameworkElement CreatePeek(PeekRequest request) =>
        ExtrasUi.HudPeek(request.Payload as HudPayload ?? Done("файл"));

    public void Start()
    {
        var dir = DownloadsDir();
        if (!Directory.Exists(dir)) return;
        _watcher = new FileSystemWatcher(dir) { NotifyFilter = NotifyFilters.FileName, IncludeSubdirectories = false };
        _watcher.Created += (_, e) => OnFile(e.Name);
        _watcher.Renamed += (_, e) => OnFile(e.Name);   // Chrome/Edge/Firefox rename .crdownload/.part to the final name
        _watcher.EnableRaisingEvents = true;
    }

    public void Stop()
    {
        _watcher?.Dispose();
        _watcher = null;
        ctx.Hub.DismissPeek(PeekKey);
    }

    void OnFile(string? name)
    {
        if (name == null || !DownloadNames.IsFinished(name)) return;
        ctx.Ui.BeginInvoke(() => ctx.Hub.RequestPeek(
            new PeekRequest(ActivityKind.Downloads, PeekKey, TimeSpan.FromSeconds(4), false, 50, Done(name))));
    }

    static HudPayload Done(string name) => new("", "BlueBrush", "Загрузка завершена", name);

    /// <summary>The user's real Downloads folder (it can be moved), else %USERPROFILE%\Downloads.</summary>
    static string DownloadsDir()
    {
        const string key = @"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders";
        var raw = Registry.CurrentUser.OpenSubKey(key)?.GetValue("{374DE290-123F-4565-9164-39C4925E467B}",
            null, RegistryValueOptions.DoNotExpandEnvironmentNames) as string;
        return string.IsNullOrWhiteSpace(raw)
            ? Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), "Downloads")
            : Environment.ExpandEnvironmentVariables(raw);
    }

    public void ApplyDemo(string scenario)
    {
        if (scenario == "download")
            ctx.Hub.RequestPeek(new PeekRequest(ActivityKind.Downloads, PeekKey, TimeSpan.Zero, true, 50, Done("Отчёт за ноябрь.pdf")));
    }
}
