using DynamicIsland.Core.Island;

namespace DynamicIsland.UI;

/// <summary>A rectangle in window DIP.</summary>
public readonly record struct Box(double Left, double Top, double Right, double Bottom)
{
    public bool Intersects(Box o) => Left < o.Right && o.Left < Right && Top < o.Bottom && o.Top < Bottom;
}

/// <summary>
/// Where the mic / camera dots sit. Pure. The dots live in a strip reserved at the right edge of the shape: the island is
/// widened by the strip on both sides (stays symmetric), the content keeps its own width and never reaches the strip.
/// </summary>
public static class PrivacyDotsLayout
{
    public const double Dot = 6, Step = 10, Pad = 6, Size = 6;

    static int Count(bool mic, bool cam) => (mic ? 1 : 0) + (cam ? 1 : 0);

    /// <summary>Strip width at one side; 0 when no dots or when the shape carries no content (idle, hidden).</summary>
    public static double Reserve(bool mic, bool cam, IslandMode mode) =>
        mode is IslandMode.Compact or IslandMode.Peek or IslandMode.Expanded && Count(mic, cam) > 0 ? Count(mic, cam) * Step + Pad : 0;

    public static IslandVisual Widen(IslandVisual v, double reserve) =>
        reserve <= 0 ? v : v with { Size = v.Size with { Width = v.Size.Width + 2 * reserve } };

    /// <summary>Box of the content layer: the shape without the strip on both sides.</summary>
    public static Box Content(IslandSize size, double centerX, double reserve) =>
        new(centerX - size.Width / 2 + reserve, 0, centerX + size.Width / 2 - reserve, size.Height);

    public static Box Dots(IslandSize size, double centerX, bool mic, bool cam, double reserve)
    {
        double w = Count(mic, cam) * Step, right = centerX + size.Width / 2;
        double left = reserve > 0 ? right - reserve + Pad / 2 : right - 12 - w;
        double top = (Math.Min(size.Height, 36) - Size) / 2;
        return new Box(left, top, left + w, top + Size);
    }
}
