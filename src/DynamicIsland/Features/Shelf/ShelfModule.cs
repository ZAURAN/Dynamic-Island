using DynamicIsland.UI;
using DynamicIsland.UI.Composition;

namespace DynamicIsland.Features.Shelf;

public sealed class ShelfModule : IFeatureModule
{
    public int Order => 50;
    public IIslandFeature Create(FeatureContext ctx) => new ShelfFeature(ctx);
}
