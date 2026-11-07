using DynamicIsland.UI;
using DynamicIsland.UI.Composition;

namespace DynamicIsland.Features.TimerHud;

public sealed class TimerModule : IFeatureModule
{
    public int Order => 40;
    public IIslandFeature Create(FeatureContext ctx) => new TimerFeature(ctx);
}
