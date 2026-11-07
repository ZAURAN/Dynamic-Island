using System.Windows;
using System.Windows.Controls.Primitives;
using System.Windows.Media;
using DynamicIsland.Core.Island;

namespace DynamicIsland.UI.Controls;

/// <summary>iOS switch 51×31: green track when on, white knob sliding on a spring. Template in UI/Theme.xaml.</summary>
public class ToggleSwitch : ToggleButton
{
    const double Travel = 20;            // 51 − 27 − 2·2
    readonly Spring _pos = new(0, 0.32, 0.78);
    readonly Func<double, bool> _frame;
    TranslateTransform? _knob;
    UIElement? _onTrack;

    public ToggleSwitch()
    {
        _frame = Frame;
        _ = new PressScale(this);
    }

    public override void OnApplyTemplate()
    {
        base.OnApplyTemplate();
        _knob = null;
        if (GetTemplateChild("PART_Knob") is UIElement knob)
            knob.RenderTransform = _knob = new TranslateTransform();   // template freezables are frozen/shared
        _onTrack = GetTemplateChild("PART_OnTrack") as UIElement;
        _pos.Snap(IsChecked == true ? 1 : 0);
        Frame(0);
    }

    protected override void OnChecked(RoutedEventArgs e) { base.OnChecked(e); Animate(1); }
    protected override void OnUnchecked(RoutedEventArgs e) { base.OnUnchecked(e); Animate(0); }

    void Animate(double target)
    {
        if (_knob == null) { _pos.Snap(target); return; }
        _pos.Target = target;
        SpringDriver.Run(_frame);
    }

    bool Frame(double dt)
    {
        bool moving = _pos.Step(dt);
        if (_knob != null) _knob.X = _pos.Value * Travel;
        if (_onTrack != null) _onTrack.Opacity = Math.Clamp(_pos.Value, 0, 1);
        return moving;
    }
}
