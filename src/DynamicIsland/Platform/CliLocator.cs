using System.Diagnostics;
using System.IO;
using System.Text;

namespace DynamicIsland.Platform;

/// <summary>Finds installed CLIs (PATH + <c>%APPDATA%\npm</c>) and builds a safe start for them.</summary>
public sealed class CliLocator
{
    readonly IReadOnlyList<string> _dirs;

    public CliLocator() : this(DefaultSearchDirs()) { }

    /// <summary>Searches only <paramref name="searchDirs"/> (tests).</summary>
    public CliLocator(IEnumerable<string> searchDirs) => _dirs = searchDirs.ToList();

    public static IReadOnlyList<string> DefaultSearchDirs()
    {
        var dirs = (Environment.GetEnvironmentVariable("PATH") ?? "")
            .Split(';', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries)
            .Select(d => d.Trim('"'))
            .ToList();
        // The island starts from the Run key / Explorer, whose PATH may predate a fresh `npm i -g`.
        dirs.Add(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "npm"));
        return dirs;
    }

    /// <summary>Full path of <c>name.exe</c> in any search dir, else <c>name.cmd</c>; null if not installed.</summary>
    public string? Find(string name)
    {
        foreach (var ext in new[] { ".exe", ".cmd" })
            foreach (var dir in _dirs)
            {
                try
                {
                    var path = Path.Combine(dir, name + ext);
                    if (File.Exists(path)) return path;
                }
                catch (ArgumentException) { /* malformed PATH entry */ }
            }
        return null;
    }

    /// <summary>
    /// A hidden, redirected-later start of <paramref name="resolvedPath"/>. A <c>.cmd</c> goes through
    /// <c>cmd.exe /d /s /c</c> with every argument quoted; arguments are ours (never user text — that goes through stdin),
    /// and ones cmd.exe would reinterpret even inside quotes (<c>"</c>, <c>%</c>, line breaks) are refused.
    /// </summary>
    public ProcessStartInfo Build(string resolvedPath, IEnumerable<string> fixedArgs)
    {
        var psi = new ProcessStartInfo { UseShellExecute = false, CreateNoWindow = true };
        var args = fixedArgs.ToList();
        if (!resolvedPath.EndsWith(".cmd", StringComparison.OrdinalIgnoreCase) && !resolvedPath.EndsWith(".bat", StringComparison.OrdinalIgnoreCase))
        {
            psi.FileName = resolvedPath;
            foreach (var a in args) psi.ArgumentList.Add(a);
            return psi;
        }

        var line = new StringBuilder("/d /s /c \"").Append(Quote(resolvedPath));
        foreach (var a in args) line.Append(' ').Append(Quote(a));
        psi.FileName = Environment.GetEnvironmentVariable("ComSpec") is { Length: > 0 } comspec && comspec.EndsWith("cmd.exe", StringComparison.OrdinalIgnoreCase)
            ? comspec : Path.Combine(Environment.SystemDirectory, "cmd.exe");
        psi.Arguments = line.Append('"').ToString();
        return psi;
    }

    static string Quote(string arg)
    {
        if (arg.IndexOfAny(['"', '%', '\r', '\n']) >= 0)
            throw new ArgumentException("argument can't pass through cmd.exe safely: " + arg, nameof(arg));
        return "\"" + arg + "\"";
    }
}
