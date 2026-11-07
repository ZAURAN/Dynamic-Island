using System.IO;
using System.Windows.Threading;
using DynamicIsland.Core.Island;
using DynamicIsland.Core.Settings;
using DynamicIsland.Features.TimerHud;
using DynamicIsland.Platform;
using DynamicIsland.UI;
using DynamicIsland.UI.Composition;

namespace DynamicIsland.Tests.Extras;

public sealed class ExtrasModulesTests : IDisposable
{
    readonly string _dir = Path.Combine(Path.GetTempPath(), "di-modules-" + Guid.NewGuid().ToString("N"));
    readonly SettingsStore _store;
    readonly FeatureContext _ctx;
    readonly ActivityHub _hub = new();

    public ExtrasModulesTests()
    {
        Directory.CreateDirectory(_dir);
        _store = new SettingsStore(Path.Combine(_dir, "settings.json"));
        _ctx = new FeatureContext(_hub, new AppPaths(_dir), _store, _store.Load(), Dispatcher.CurrentDispatcher, false, AppArgs.Parse([]));
    }

    public void Dispose() { try { Directory.Delete(_dir, true); } catch { } }

    static readonly ActivityKind[] Mine = [ActivityKind.Timer, ActivityKind.Shelf, ActivityKind.Battery, ActivityKind.Keyboard, ActivityKind.Privacy];

    [Fact]
    public void The_app_discovers_the_five_activities_in_tab_order()
    {
        var m = new FeatureManager(_ctx);
        Assert.Equal(Mine, m.Features.Select(f => f.Kind).Where(Mine.Contains));
        Assert.Equal([ActivityKind.Timer, ActivityKind.Shelf], m.Features.Where(f => f.HasExpandedPage && Mine.Contains(f.Kind)).Select(f => f.Kind));
    }

    [Fact]
    public void Switching_each_activity_off_and_on_in_settings_needs_no_restart()
    {
        var m = new FeatureManager(_ctx);
        m.StartEnabled();
        var timer = m.Features.OfType<TimerFeature>().Single();
        timer.StartTimer(TimeSpan.FromMinutes(5));
        Assert.Equal(ActivityKind.Timer, _hub.Primary);

        var off = _store.Load();
        off.Features.Timer = off.Features.Shelf = off.Features.Battery = off.Features.Keyboard = off.Features.Privacy = false;
        _store.Save(off);
        Assert.Null(_hub.Primary);                       // timer stopped and its presence is gone
        Assert.False(timer.Model.IsRunning);
        Assert.False(m.IsEnabled(ActivityKind.Timer));

        var on = _store.Load();
        on.Features.Timer = on.Features.Shelf = on.Features.Battery = on.Features.Keyboard = on.Features.Privacy = true;
        _store.Save(on);
        Assert.True(m.IsEnabled(ActivityKind.Privacy));
        timer.StartTimer(TimeSpan.FromMinutes(1));
        Assert.Equal(ActivityKind.Timer, _hub.Primary);

        _store.Save(off);                                // leave nothing polling
    }
}
