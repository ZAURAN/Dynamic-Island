using DynamicIsland.Core.Island;
using DynamicIsland.Core.Settings;

namespace DynamicIsland.Tests;

public class IslandPresenterTests
{
    static readonly PeekRequest Peek = new(ActivityKind.Agents, "agents", TimeSpan.FromSeconds(4), false, 40, null);

    static PresenterInput In(ActivityKind? primary = null, ActivityKind? secondary = null, PeekRequest? peek = null,
        bool hovering = false, bool pinned = false, bool force = false, ActivityKind? page = null,
        bool fullscreen = false, bool byUser = false, IdleStyle idle = IdleStyle.Pill,
        double compactWidth = 360, double pageHeight = 260) =>
        new(primary, secondary, peek, hovering, pinned, force, page, fullscreen, byUser, idle, compactWidth, pageHeight);

    static IslandVisual C(PresenterInput i) => IslandPresenter.Compute(i);

    [Fact]
    public void Hidden_wins_over_everything()
    {
        Assert.Equal(IslandMode.Hidden, C(In(ActivityKind.Media, peek: Peek, hovering: true, force: true, fullscreen: true)).Mode);
        Assert.Equal(IslandMode.Hidden, C(In(ActivityKind.Media, pinned: true, byUser: true)).Mode);
        Assert.Equal(0, C(In(fullscreen: true)).Size.Height);
    }

    [Fact]
    public void Tucked_shrinks_compact_and_pill_to_sliver_but_keeps_peek_and_hover()
    {
        Assert.Equal(IslandLayout.IdleSliver, C(In(ActivityKind.Media) with { Tucked = true }).Size);
        Assert.Equal(IslandLayout.IdleSliver, C(In() with { Tucked = true }).Size);
        Assert.Equal(IslandMode.Hidden, C(In(idle: IdleStyle.Hidden) with { Tucked = true }).Mode);
        Assert.Equal(IslandMode.Peek, C(In(ActivityKind.Media, peek: Peek) with { Tucked = true }).Mode);
        Assert.Equal(IslandMode.Expanded, C(In(ActivityKind.Media, hovering: true) with { Tucked = true }).Mode);
    }

    [Fact]
    public void Hover_pin_or_force_expand_to_requested_then_primary_then_media()
    {
        var v = C(In(ActivityKind.Agents, peek: Peek, hovering: true, page: ActivityKind.Chat));
        Assert.Equal(IslandMode.Expanded, v.Mode);
        Assert.Equal(ActivityKind.Chat, v.Content);
        Assert.Equal(ActivityKind.Agents, C(In(ActivityKind.Agents, pinned: true)).Content);
        Assert.Equal(ActivityKind.Media, C(In(force: true)).Content);
        Assert.Null(v.Bubble);
    }

    [Fact]
    public void Expanded_size_is_560_wide_height_clamped_200_to_400_radius_36()
    {
        Assert.Equal(new IslandSize(560, 260, 36), C(In(hovering: true, pageHeight: 260)).Size);
        Assert.Equal(200, C(In(hovering: true, pageHeight: 120)).Size.Height);
        Assert.Equal(400, C(In(hovering: true, pageHeight: 900)).Size.Height);
    }

    [Fact]
    public void Peek_beats_compact_and_uses_peek_size()
    {
        var v = C(In(ActivityKind.Media, ActivityKind.Timer, peek: Peek));
        Assert.Equal(IslandMode.Peek, v.Mode);
        Assert.Equal(ActivityKind.Agents, v.Content);
        Assert.Equal(new IslandSize(400, 76, 28), v.Size);
    }

    [Fact]
    public void Compact_shows_primary_with_secondary_bubble_and_clamps_width()
    {
        var v = C(In(ActivityKind.Media, ActivityKind.Agents, compactWidth: 350));
        Assert.Equal(IslandMode.Compact, v.Mode);
        Assert.Equal(ActivityKind.Media, v.Content);
        Assert.Equal(ActivityKind.Agents, v.Bubble);
        Assert.Equal(new IslandSize(350, 36, 16), v.Size);
        Assert.Equal(200, C(In(ActivityKind.Media, compactWidth: 120)).Size.Width);
        Assert.Equal(420, C(In(ActivityKind.Media, compactWidth: 999)).Size.Width);
        Assert.Null(C(In(ActivityKind.Media)).Bubble);
    }

    [Fact]
    public void Idle_follows_idle_style()
    {
        var pill = C(In());
        Assert.Equal(IslandMode.Idle, pill.Mode);
        Assert.Equal(new IslandSize(180, 30, 13), pill.Size);
        Assert.Null(pill.Content);

        var sliver = C(In(idle: IdleStyle.Sliver));
        Assert.Equal(IslandMode.Idle, sliver.Mode);
        Assert.Equal(new IslandSize(120, 5, 2.5), sliver.Size);

        Assert.Equal(IslandMode.Hidden, C(In(idle: IdleStyle.Hidden)).Mode);
        Assert.Equal(IslandMode.Expanded, C(In(idle: IdleStyle.Hidden, hovering: true)).Mode);   // hover zone stays
    }
}
