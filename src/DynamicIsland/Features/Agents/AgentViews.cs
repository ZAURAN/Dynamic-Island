using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Shapes;
using DynamicIsland.Core.Agents;
using DynamicIsland.UI.Controls;

namespace DynamicIsland.Features.Agents;

/// <summary>
/// Claude starburst (coral) or Codex «&gt;_» (white). Working: the star spins and breathes (0.9↔1.0, 1.2 s), the cursor
/// blinks. All working glyphs share one animated transform, so a re-created element continues the motion without a jump;
/// the animations run only while at least one working glyph is on screen.
/// </summary>
sealed class AgentGlyph : Grid
{
    static readonly RotateTransform SpinAngle = new();
    static readonly ScaleTransform Breath = new(1, 1);
    static readonly TransformGroup Spin = new() { Children = { Breath, SpinAngle } };
    static readonly SolidColorBrush BlinkingCursor = new(Color.FromRgb(0xF5, 0xF5, 0xF7));
    static readonly Geometry Starburst = BuildStarburst();
    static int _users;

    readonly double _size;
    AgentProvider? _provider;
    FrameworkElement? _star;
    TextBlock? _cursor;
    bool _working, _holding;

    public AgentGlyph(double size)
    {
        _size = size;
        Width = Height = size;
        Loaded += (_, _) => Sync();
        Unloaded += (_, _) => Sync();
    }

    public void Set(AgentProvider provider, bool working)
    {
        if (provider != _provider)
        {
            _provider = provider;
            Children.Clear();
            _star = null;
            _cursor = null;
            Children.Add(provider == AgentProvider.Codex ? CodexMark() : ClaudeMark());
        }
        _working = working;
        Sync();
    }

    void Sync()
    {
        bool want = _working && IsLoaded;
        if (want != _holding)
        {
            _holding = want;
            if (want) { if (_users++ == 0) StartShared(); }
            else if (--_users == 0) StopShared();
        }
        if (_star != null) _star.RenderTransform = _holding ? Spin : Transform.Identity;
        if (_cursor != null) _cursor.Foreground = _holding ? BlinkingCursor : AgentsFeature.Brush("CodexBrush");
    }

    FrameworkElement ClaudeMark()
    {
        var path = new Path
        {
            Data = Starburst, Stroke = AgentsFeature.Brush("ClaudeBrush"), StrokeThickness = 2.5,
            StrokeStartLineCap = PenLineCap.Round, StrokeEndLineCap = PenLineCap.Round,
        };
        _star = new Viewbox { Child = new Canvas { Width = 24, Height = 24, Children = { path } }, RenderTransformOrigin = new Point(0.5, 0.5) };
        return _star;
    }

    FrameworkElement CodexMark()
    {
        TextBlock Part(string s) => new()
        {
            Text = s, FontFamily = AgentsFeature.Font("MonoFont"), FontSize = _size * 0.78, FontWeight = FontWeights.Bold,
            Foreground = AgentsFeature.Brush("CodexBrush"), VerticalAlignment = VerticalAlignment.Center,
        };
        _cursor = Part("_");
        return new StackPanel
        {
            Orientation = Orientation.Horizontal, HorizontalAlignment = HorizontalAlignment.Center, VerticalAlignment = VerticalAlignment.Center,
            Children = { Part(">"), _cursor },
        };
    }

    static void StartShared()
    {
        var spin = new DoubleAnimation(0, 360, TimeSpan.FromSeconds(6)) { RepeatBehavior = RepeatBehavior.Forever };
        var breath = new DoubleAnimation(0.9, 1.0, TimeSpan.FromSeconds(0.6))
        {
            AutoReverse = true, RepeatBehavior = RepeatBehavior.Forever, EasingFunction = new SineEase { EasingMode = EasingMode.EaseInOut },
        };
        var blink = new DoubleAnimationUsingKeyFrames
        {
            Duration = TimeSpan.FromSeconds(1), RepeatBehavior = RepeatBehavior.Forever,
            KeyFrames = { new DiscreteDoubleKeyFrame(1, KeyTime.FromTimeSpan(TimeSpan.Zero)), new DiscreteDoubleKeyFrame(0, KeyTime.FromTimeSpan(TimeSpan.FromSeconds(0.5))) },
        };
        // ponytail: 30 fps is plenty for a 16 px star and halves the software-rendered frames; raise if it looks choppy
        foreach (var t in new Timeline[] { spin, breath, blink }) Timeline.SetDesiredFrameRate(t, 30);
        SpinAngle.BeginAnimation(RotateTransform.AngleProperty, spin);
        Breath.BeginAnimation(ScaleTransform.ScaleXProperty, breath);
        Breath.BeginAnimation(ScaleTransform.ScaleYProperty, breath);
        BlinkingCursor.BeginAnimation(Brush.OpacityProperty, blink);
    }

    static void StopShared()
    {
        SpinAngle.BeginAnimation(RotateTransform.AngleProperty, null);
        Breath.BeginAnimation(ScaleTransform.ScaleXProperty, null);
        Breath.BeginAnimation(ScaleTransform.ScaleYProperty, null);
        BlinkingCursor.BeginAnimation(Brush.OpacityProperty, null);
    }

    /// <summary>12 uneven rays from the center, like Claude's mark (24×24 box).</summary>
    static Geometry BuildStarburst()
    {
        double[] length = [10.6, 8.8, 10.2, 8.2, 10.8, 9.2, 10.0, 8.5, 10.5, 9.0, 10.3, 8.7];
        var g = new StreamGeometry();
        using (var c = g.Open())
        {
            for (int i = 0; i < length.Length; i++)
            {
                double a = (i * 30 + (i % 2) * 4 - 90) * Math.PI / 180;
                c.BeginFigure(new Point(12 + 1.2 * Math.Cos(a), 12 + 1.2 * Math.Sin(a)), false, false);
                c.LineTo(new Point(12 + length[i] * Math.Cos(a), 12 + length[i] * Math.Sin(a)), true, false);
            }
        }
        g.Freeze();
        return g;
    }
}

static class AgentViews
{
    /// <summary>Green check; <paramref name="draw"/> = the stroke draws itself in 300 ms when shown.</summary>
    public static FrameworkElement CheckMark(double size, bool draw)
    {
        const double thickness = 2.6, length = 15.9;          // polyline length in the 24 box
        var path = new Path
        {
            Data = Geometry.Parse("M6.5,12.5 L10.2,16.2 L17.5,8.5"), Stroke = AgentsFeature.Brush("GreenBrush"),
            StrokeThickness = thickness, StrokeStartLineCap = PenLineCap.Round, StrokeEndLineCap = PenLineCap.Round,
            StrokeLineJoin = PenLineJoin.Round,
        };
        if (draw)
        {
            double dash = length / thickness + 0.5;              // dash units are multiples of the thickness
            path.StrokeDashArray = new DoubleCollection { dash, 50 };
            path.StrokeDashOffset = dash;
            path.Loaded += (_, _) => path.BeginAnimation(Shape.StrokeDashOffsetProperty,
                new DoubleAnimation(dash, 0, TimeSpan.FromMilliseconds(300)) { BeginTime = TimeSpan.FromMilliseconds(120), EasingFunction = new CubicEase { EasingMode = EasingMode.EaseOut } });
        }
        return new Viewbox { Width = size, Height = size, Child = new Canvas { Width = 24, Height = 24, Children = { path } } };
    }

    /// <summary>Capsule text button; acts only on a <see cref="FullClick"/>.</summary>
    public static Border Pill(string text, Brush background, Brush foreground, Action act)
    {
        var label = AgentsFeature.Text("CompactText", text);
        label.Foreground = foreground;
        label.HorizontalAlignment = HorizontalAlignment.Center;
        var pill = new Border
        {
            Height = 28, CornerRadius = new CornerRadius(14), Padding = new Thickness(14, 0, 14, 0), Margin = new Thickness(0, 0, 8, 0),
            Background = background, Child = label, Cursor = Cursors.Hand,
        };
        _ = new PressScale(pill);
        pill.MouseEnter += (_, _) => pill.Opacity = 0.82;
        pill.MouseLeave += (_, _) => pill.Opacity = 1;
        var click = new FullClick();
        pill.IsVisibleChanged += (_, e) => { if ((bool)e.NewValue) click.Shown(DateTime.UtcNow); else click.Hidden(); };
        pill.MouseLeftButtonDown += (_, e) =>
        {
            if (!click.Press(DateTime.UtcNow)) return;
            e.Handled = true;
            if (!pill.CaptureMouse()) click.Cancel();     // without capture a release elsewhere would leave it armed
        };
        pill.MouseLeftButtonUp += (_, e) =>
        {
            bool clicked = click.Release(new Rect(pill.RenderSize).Contains(e.GetPosition(pill)));
            pill.ReleaseMouseCapture();
            if (clicked) act();
        };
        pill.LostMouseCapture += (_, _) => click.Cancel();
        return pill;
    }

    /// <summary>Orange rim along the island's sides and bottom, pulsing on a 2 s cycle (drawn inside the shape).</summary>
    public static FrameworkElement PulseRim(double bottomRadius)
    {
        var orange = AgentsFeature.Brush("OrangeBrush");
        var corner = new CornerRadius(0, 0, bottomRadius, bottomRadius);
        var rim = new Grid
        {
            IsHitTestVisible = false,
            Children =
            {
                new Border { BorderBrush = orange, BorderThickness = new Thickness(7, 0, 7, 7), CornerRadius = corner, Opacity = 0.22 },
                new Border { BorderBrush = orange, BorderThickness = new Thickness(2, 0, 2, 2), CornerRadius = corner },
            },
        };
        var pulse = new DoubleAnimation(1, 0.35, TimeSpan.FromSeconds(1))
        {
            AutoReverse = true, RepeatBehavior = RepeatBehavior.Forever, EasingFunction = new SineEase { EasingMode = EasingMode.EaseInOut },
        };
        Timeline.SetDesiredFrameRate(pulse, 30);
        rim.Loaded += (_, _) => rim.BeginAnimation(UIElement.OpacityProperty, pulse);
        rim.Unloaded += (_, _) => rim.BeginAnimation(UIElement.OpacityProperty, null);
        return rim;
    }

    public static StackPanel Row(params UIElement[] items)
    {
        var p = new StackPanel { Orientation = Orientation.Horizontal, VerticalAlignment = VerticalAlignment.Center };
        foreach (var i in items)
        {
            if (i is FrameworkElement fe) fe.VerticalAlignment = VerticalAlignment.Center;
            p.Children.Add(i);
        }
        return p;
    }

    public static Grid Circle(double size, Color tint, UIElement content) => new()
    {
        Width = size, Height = size,
        Children = { new Ellipse { Fill = new SolidColorBrush(Color.FromArgb(0x33, tint.R, tint.G, tint.B)) }, content },
    };
}

/// <summary>
/// When a button may answer for the user: a full click (press and release on the button) whose press comes at least
/// <see cref="ArmDelay"/> after the button appeared. A press that opened the island, or a button that popped up under
/// the cursor, never counts.
/// </summary>
internal sealed class FullClick
{
    public static readonly TimeSpan ArmDelay = TimeSpan.FromMilliseconds(400);

    DateTime _shownAt = DateTime.MaxValue;     // not on screen
    bool _armed;

    public void Shown(DateTime now) { _shownAt = now; _armed = false; }
    public void Hidden() { _shownAt = DateTime.MaxValue; _armed = false; }
    public bool Press(DateTime now) => _armed = now - _shownAt >= ArmDelay;
    public bool Release(bool inside) { bool click = _armed && inside; _armed = false; return click; }
    public void Cancel() => _armed = false;
}
