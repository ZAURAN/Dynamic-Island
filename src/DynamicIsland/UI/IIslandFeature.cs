using System.Windows;
using DynamicIsland.Core.Island;

namespace DynamicIsland.UI;

/// <summary>
/// One activity shown by the island. Elements are created by the window when needed (a new instance per
/// call); bind them to the feature's view model so a re-created element shows the same state.
/// All members are called on the UI thread.
/// </summary>
public interface IIslandFeature
{
    ActivityKind Kind { get; }
    string Title { get; }                 // Russian tab name: «Музыка», «Агенты», «Спросить», «Таймер», «Полка»
    string Glyph { get; }                 // Segoe Fluent Icons code point for tab and bubble
    bool HasExpandedPage { get; }
    double CompactContentWidth { get; }   // DIP, feeds IslandLayout.Compact (whole island width, clamped 200..420)
    double ExpandedPageHeight { get; }    // DIP of the page area; the window adds its chrome (tabs, padding)
    FrameworkElement CreateCompactLeft();
    FrameworkElement CreateCompactRight();
    FrameworkElement CreatePeek(PeekRequest request);   // same CoalesceKey re-peeked → called again, swapped without transition
    FrameworkElement? CreateExpandedPage();             // laid out in IslandWindow.PageWidth × ExpandedPageHeight
    FrameworkElement CreateBubbleIcon();                // ~18 DIP glyph, centered in the 36×36 bubble
    void Start();                          // feature enabled → start its services, publish presence
    void Stop();                           // disabled → stop services, SetPresence(kind, 0)
    void ApplyDemo(string scenario);       // demo mode: fill view model with fake data (ignore unknown scenarios)
}
