using DynamicIsland.Core.Island;

namespace DynamicIsland.Core.Settings;

public enum IdleStyle { Pill, Sliver, Hidden }

public enum ChatProvider { Claude, Codex }

public sealed class AppSettings
{
    public int SchemaVersion { get; set; } = 1;
    public bool FirstRunDone { get; set; }
    public bool Autostart { get; set; } = true;
    public string? MonitorDeviceName { get; set; }          // null = primary
    public bool HideInFullscreen { get; set; } = true;
    public bool TuckOverWindows { get; set; } = true;
    public IdleStyle IdleStyle { get; set; } = IdleStyle.Pill;
    public FeatureToggles Features { get; set; } = new();
    public ChatProvider DefaultChatProvider { get; set; } = ChatProvider.Claude;
    public bool ChatHotkey { get; set; } = true;             // Ctrl+Alt+Space
    public string ChatHotkeyCombo { get; set; } = "Ctrl+Alt+Space";   // preferred combo (D01): one of HotkeyChoices.All; taken → first free of the rest
    public bool ClaudeConnected { get; set; }
    public bool CodexApprovalsConnected { get; set; }
    public bool ApprovalsInIsland { get; set; } = true;
    public int ApprovalTimeoutSec { get; set; } = 60;        // clamp 15..300
    public int HookPort { get; set; } = 47823;
    public string HookToken { get; set; } = "";              // 32 hex chars, generated on first load if empty
}

public sealed class FeatureToggles
{
    public bool Media { get; set; } = true;
    public bool Agents { get; set; } = true;
    public bool Chat { get; set; } = true;
    public bool Timer { get; set; } = true;
    public bool Shelf { get; set; } = true;
    public bool VolumeHud { get; set; } = true;
    public bool Battery { get; set; } = true;
    public bool Keyboard { get; set; } = true;
    public bool Privacy { get; set; } = true;
    public bool Downloads { get; set; } = true;

    /// <summary>Kind → toggle (interfaces «Feature composition»). Kinds without a toggle (Onboarding) are always on.</summary>
    public bool IsEnabled(ActivityKind kind) => kind switch
    {
        ActivityKind.Media => Media,
        ActivityKind.Agents => Agents,
        ActivityKind.Chat => Chat,
        ActivityKind.Timer => Timer,
        ActivityKind.Shelf => Shelf,
        ActivityKind.Volume => VolumeHud,
        ActivityKind.Battery => Battery,
        ActivityKind.Keyboard => Keyboard,
        ActivityKind.Privacy => Privacy,
        ActivityKind.Downloads => Downloads,
        _ => true,
    };
}
