namespace DynamicIsland.Core.Island;

/// <summary>Island sizes in DIP — spec «Дизайн».</summary>
public static class IslandLayout
{
    public static IslandSize IdlePill = new(180, 30, 13);
    public static IslandSize IdleSliver = new(120, 5, 2.5);
    public static IslandSize Peek = new(400, 76, 28);
    public static IslandSize Bubble = new(36, 36, 18);
    /// <summary>Hidden: collapsed into the top edge (zero height), so hiding is a smooth shrink.</summary>
    public static IslandSize HiddenSize = new(120, 0, 0);

    public const double ShoulderRadius = 8, BubbleGap = 6, HoverMargin = 24;

    public static IslandSize Compact(double contentWidth) => new(Math.Clamp(contentWidth, 200, 420), 36, 16);

    public static IslandSize Expanded(double pageHeight) => new(560, Math.Clamp(pageHeight, 200, 400), 36);

    public static (double w, double h) WindowSize = (760, 460);
}
