namespace DynamicIsland.Core.Media;

/// <summary>Accent color of an artwork (spec «Дизайн»: saturated, lightened to L ≥ 55 %, no artwork → #F5F5F7).</summary>
public static class ColorExtractor
{
    public static readonly (byte r, byte g, byte b) Neutral = (245, 245, 247);

    const int Buckets = 24;          // 15° hue buckets
    const double MinSaturation = 0.2, MinL = 0.08, MaxL = 0.95, MinCoverage = 0.02, TargetL = 0.55;

    /// <summary>
    /// Saturation-weighted average of the pixels around the dominant hue (bucket ± 1, so a 60/40 red/blue cover
    /// gives red, not purple), lightened to HSL L ≥ 0.55. Near-gray images → <see cref="Neutral"/>.
    /// Samples ≤ ~4096 pixels; pixels with alpha &lt; 128 are skipped.
    /// </summary>
    public static (byte r, byte g, byte b) Dominant(ReadOnlySpan<byte> bgra, int width, int height)
    {
        if (width <= 0 || height <= 0 || bgra.Length < width * height * 4) return Neutral;
        Span<double> weight = stackalloc double[Buckets], sumR = stackalloc double[Buckets],
                     sumG = stackalloc double[Buckets], sumB = stackalloc double[Buckets];
        int step = Math.Max(1, (int)Math.Sqrt(width * (double)height / 4096));
        int sampled = 0;
        for (int y = 0; y < height; y += step)
            for (int x = 0; x < width; x += step)
            {
                int i = (y * width + x) * 4;
                if (bgra[i + 3] < 128) continue;
                sampled++;
                byte b = bgra[i], g = bgra[i + 1], r = bgra[i + 2];
                var (h, s, l) = ToHsl(r, g, b);
                if (s < MinSaturation || l < MinL || l > MaxL) continue;
                int k = (int)(h / 360 * Buckets) % Buckets;
                weight[k] += s; sumR[k] += r * s; sumG[k] += g * s; sumB[k] += b * s;
            }

        double total = 0;
        foreach (var w in weight) total += w;
        if (sampled == 0 || total < sampled * MinCoverage) return Neutral;

        int best = 0;
        double bestW = -1;
        for (int k = 0; k < Buckets; k++)
        {
            double w = weight[(k + Buckets - 1) % Buckets] + weight[k] + weight[(k + 1) % Buckets];
            if (w > bestW) { bestW = w; best = k; }
        }
        double wr = 0, wg = 0, wb = 0, ws = 0;
        for (int d = -1; d <= 1; d++)
        {
            int k = (best + d + Buckets) % Buckets;
            wr += sumR[k]; wg += sumG[k]; wb += sumB[k]; ws += weight[k];
        }
        var (hh, ss, ll) = ToHsl(wr / ws, wg / ws, wb / ws);
        return FromHsl(hh, ss, Math.Max(ll, TargetL));
    }

    /// <summary>RGB 0..255 → (hue 0..360, saturation 0..1, lightness 0..1).</summary>
    static (double h, double s, double l) ToHsl(double r, double g, double b)
    {
        r /= 255; g /= 255; b /= 255;
        double max = Math.Max(r, Math.Max(g, b)), min = Math.Min(r, Math.Min(g, b));
        double l = (max + min) / 2, d = max - min;
        if (d < 1e-9) return (0, 0, l);
        double s = d / (1 - Math.Abs(2 * l - 1));
        double h = max == r ? (g - b) / d % 6 : max == g ? (b - r) / d + 2 : (r - g) / d + 4;
        h *= 60;
        if (h < 0) h += 360;
        return (h, Math.Min(s, 1), l);
    }

    static (byte r, byte g, byte b) FromHsl(double h, double s, double l)
    {
        double c = (1 - Math.Abs(2 * l - 1)) * s;
        double x = c * (1 - Math.Abs(h / 60 % 2 - 1));
        double m = l - c / 2;
        var (r, g, b) = (int)(h / 60) switch
        {
            0 => (c, x, 0.0),
            1 => (x, c, 0.0),
            2 => (0.0, c, x),
            3 => (0.0, x, c),
            4 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        static byte B(double v) => (byte)Math.Clamp(Math.Round(v * 255, MidpointRounding.AwayFromZero), 0, 255);
        return (B(r + m), B(g + m), B(b + m));
    }
}
