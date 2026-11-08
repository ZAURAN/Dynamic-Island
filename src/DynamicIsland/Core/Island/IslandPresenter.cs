using DynamicIsland.Core.Settings;

namespace DynamicIsland.Core.Island;

public sealed record PresenterInput(ActivityKind? Primary, ActivityKind? Secondary, PeekRequest? Peek,
    bool Hovering, bool Pinned /*chat focus or drag in progress*/, bool ForceExpanded /*hotkey/click*/,
    ActivityKind? RequestedPage, bool HiddenByFullscreen, bool HiddenByUser, IdleStyle IdleStyle,
    double CompactContentWidth, double ExpandedPageHeight, bool Tucked = false /*a window's top edge is under the island*/);

public sealed record IslandVisual(IslandMode Mode, ActivityKind? Content, IslandSize Size, ActivityKind? Bubble);

/// <summary>Pure — the single place deciding what the island shows.</summary>
public static class IslandPresenter
{
    // order: hidden → Hidden; (Hovering||Pinned||ForceExpanded) → Expanded (page = RequestedPage ?? Primary ?? Media);
    // Peek != null → Peek; Primary != null → Compact (+ Bubble = Secondary); else Idle by IdleStyle
    // (Hidden style → Hidden mode, but the window keeps the hover zone).
    public static IslandVisual Compute(PresenterInput i)
    {
        if (i.HiddenByFullscreen || i.HiddenByUser)
            return new(IslandMode.Hidden, null, IslandLayout.HiddenSize, null);
        if (i.Hovering || i.Pinned || i.ForceExpanded)
            return new(IslandMode.Expanded, i.RequestedPage ?? i.Primary ?? ActivityKind.Media,
                       IslandLayout.Expanded(i.ExpandedPageHeight), null);
        if (i.Peek != null)
            return new(IslandMode.Peek, i.Peek.Kind, IslandLayout.Peek, null);
        if (i.Primary != null && !i.Tucked)
            return new(IslandMode.Compact, i.Primary, IslandLayout.Compact(i.CompactContentWidth), i.Secondary);
        // Tucked: only a sliver stays over the window's tabs; peeks and hover still open the island.
        return (i.Tucked && i.IdleStyle == IdleStyle.Pill ? IdleStyle.Sliver : i.IdleStyle) switch
        {
            IdleStyle.Sliver => new(IslandMode.Idle, null, IslandLayout.IdleSliver, null),
            IdleStyle.Hidden => new(IslandMode.Hidden, null, IslandLayout.HiddenSize, null),
            _ => new(IslandMode.Idle, null, IslandLayout.IdlePill, null),
        };
    }
}
