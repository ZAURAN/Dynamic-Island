using DynamicIsland.Core.Media;

namespace DynamicIsland.Tests.Media;

public sealed class ColorExtractorTests
{
    /// <summary>BGRA buffer of <paramref name="width"/>×N rows filled with the given colors in order.</summary>
    static (byte[] Bgra, int W, int H) Image(int width, params (byte r, byte g, byte b, int count)[] fills)
    {
        int total = fills.Sum(f => f.count);
        Assert.Equal(0, total % width);
        var buf = new byte[total * 4];
        int i = 0;
        foreach (var (r, g, b, count) in fills)
            for (int k = 0; k < count; k++, i += 4)
            {
                buf[i] = b; buf[i + 1] = g; buf[i + 2] = r; buf[i + 3] = 255;
            }
        return (buf, width, total / width);
    }

    static void Near((byte r, byte g, byte b) expected, (byte r, byte g, byte b) actual)
    {
        Assert.InRange(actual.r, expected.r - 1, expected.r + 1);
        Assert.InRange(actual.g, expected.g - 1, expected.g + 1);
        Assert.InRange(actual.b, expected.b - 1, expected.b + 1);
    }

    static double Lightness((byte r, byte g, byte b) c) =>
        (Math.Max(c.r, Math.Max(c.g, c.b)) + Math.Min(c.r, Math.Min(c.g, c.b))) / 2.0 / 255;

    [Fact]
    public void Light_saturated_color_is_kept()
    {
        // (100,180,255): HSL L ≈ 0.70 — already light enough, nothing to change.
        var (img, w, h) = Image(10, (100, 180, 255, 100));
        Near((100, 180, 255), ColorExtractor.Dominant(img, w, h));
    }

    [Fact]
    public void Pure_red_is_lightened_to_L_055()
    {
        // HSL(0°, 100 %, 50 %) → L 55 % = (255, 25.5, 25.5).
        var (img, w, h) = Image(10, (255, 0, 0, 100));
        Near((255, 26, 26), ColorExtractor.Dominant(img, w, h));
    }

    [Fact]
    public void Dark_navy_is_lightened_keeping_its_hue()
    {
        // (0,0,128) = HSL(240°, 100 %, 25 %) → L 55 % = (25.5, 25.5, 255).
        var (img, w, h) = Image(16, (0, 0, 128, 256));
        var c = ColorExtractor.Dominant(img, w, h);
        Near((26, 26, 255), c);
        Assert.True(Lightness(c) >= 0.55 - 0.005);
    }

    [Fact]
    public void Grayscale_image_gives_neutral_white()
    {
        var fills = Enumerable.Range(0, 10).Select(i => ((byte)(i * 25), (byte)(i * 25), (byte)(i * 25), 10)).ToArray();
        var (img, w, h) = Image(10, fills);
        Assert.Equal(((byte)245, (byte)245, (byte)247), ColorExtractor.Dominant(img, w, h));
    }

    [Fact]
    public void Saturated_pixels_win_over_a_gray_majority()
    {
        // 80 % mid-gray, 20 % green (0,200,0) = HSL(120°, 100 %, 39 %) → L 55 % = (25.5, 255, 25.5).
        var (img, w, h) = Image(10, (128, 128, 128, 80), (0, 200, 0, 20));
        Near((26, 255, 26), ColorExtractor.Dominant(img, w, h));
    }

    [Fact]
    public void Dominant_hue_wins_instead_of_a_muddy_blend()
    {
        // 60 % red, 40 % blue: a plain average would be purple (115,30,115).
        var (img, w, h) = Image(10, (200, 30, 30, 60), (30, 30, 200, 40));
        var c = ColorExtractor.Dominant(img, w, h);
        Assert.True(c.r > 200 && c.b < 80, $"expected red, got {c}");
    }
}
