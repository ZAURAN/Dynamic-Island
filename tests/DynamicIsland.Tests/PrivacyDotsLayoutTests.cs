using DynamicIsland.Core.Island;
using DynamicIsland.Core.Settings;
using DynamicIsland.UI;

namespace DynamicIsland.Tests;

public sealed class PrivacyDotsLayoutTests
{
    const double Cx = 380;

    static IslandVisual Show(IslandMode mode, bool mic, bool cam, double contentWidth = 320)
    {
        var input = new PresenterInput(
            Primary: ActivityKind.Agents, Secondary: null,
            Peek: mode == IslandMode.Peek ? new PeekRequest(ActivityKind.Agents, "k", TimeSpan.FromSeconds(3), false, 50, null) : null,
            Hovering: mode == IslandMode.Expanded, Pinned: false, ForceExpanded: false, RequestedPage: ActivityKind.Agents,
            HiddenByFullscreen: false, HiddenByUser: false, IdleStyle: IdleStyle.Pill,
            CompactContentWidth: contentWidth, ExpandedPageHeight: 240);
        var v = IslandPresenter.Compute(input);
        return PrivacyDotsLayout.Widen(v, PrivacyDotsLayout.Reserve(mic, cam, v.Mode));
    }

    [Theory]
    [InlineData(IslandMode.Compact, true, false, 420)]    // widest compact: content must not be squeezed to fit the dot
    [InlineData(IslandMode.Compact, true, true, 300)]
    [InlineData(IslandMode.Compact, false, true, 360)]
    [InlineData(IslandMode.Peek, true, true, 300)]
    [InlineData(IslandMode.Expanded, true, false, 300)]
    [InlineData(IslandMode.Expanded, true, true, 300)]
    public void Dots_never_overlap_the_content_and_the_island_grows_instead_of_squeezing_it(IslandMode mode, bool mic, bool cam, double contentWidth)
    {
        var bare = Show(mode, false, false, contentWidth);
        var v = Show(mode, mic, cam, contentWidth);
        double reserve = PrivacyDotsLayout.Reserve(mic, cam, v.Mode);

        var content = PrivacyDotsLayout.Content(v.Size, Cx, reserve);
        var dots = PrivacyDotsLayout.Dots(v.Size, Cx, mic, cam, reserve);

        Assert.False(dots.Intersects(content), $"dots {dots} vs content {content}");
        Assert.Equal(bare.Size.Width, content.Right - content.Left);          // content keeps its full width
        Assert.True(v.Size.Width > bare.Size.Width);                            // the island got wider
        Assert.True(dots.Right <= Cx + v.Size.Width / 2);                       // and the dots are inside the shape
    }

    [Fact]
    public void No_dots_no_change_and_an_empty_idle_capsule_is_not_widened()
    {
        Assert.Equal(0, PrivacyDotsLayout.Reserve(false, false, IslandMode.Compact));
        Assert.Equal(0, PrivacyDotsLayout.Reserve(true, true, IslandMode.Idle));
        Assert.Equal(0, PrivacyDotsLayout.Reserve(true, true, IslandMode.Hidden));
    }
}
