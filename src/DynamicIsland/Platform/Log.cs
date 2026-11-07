using System.IO;
using System.Text;

namespace DynamicIsland.Platform;

/// <summary>File log <c>LogsDir\island.log</c>, rolls at 1 MB, keeps 3 files. Thread-safe; never throws.</summary>
public static class Log
{
    const long MaxBytes = 1024 * 1024;
    const int Keep = 3;
    static readonly object Gate = new();
    static string? _path;

    public static string? FilePath => _path;

    public static void Init(string logsDir)
    {
        try
        {
            Directory.CreateDirectory(logsDir);
            lock (Gate) _path = Path.Combine(logsDir, "island.log");
        }
        catch { /* logging must never break the island */ }
    }

    public static void Info(string message) => Write("INFO", null, message);
    public static void Info(Exception? ex, string message) => Write("INFO", ex, message);
    public static void Warn(string message) => Write("WARN", null, message);
    public static void Warn(Exception? ex, string message) => Write("WARN", ex, message);
    public static void Error(Exception? ex, string message) => Write("ERROR", ex, message);

    static void Write(string level, Exception? ex, string message)
    {
        var line = new StringBuilder()
            .Append(DateTimeOffset.Now.ToString("yyyy-MM-dd HH:mm:ss.fff zzz")).Append(' ')
            .Append(level).Append(' ').Append(message);
        if (ex != null) line.Append(" | ").Append(ex);
        line.AppendLine();
        lock (Gate)
        {
            if (_path == null) return;
            try
            {
                var fi = new FileInfo(_path);
                if (fi.Exists && fi.Length > MaxBytes) Roll();
                File.AppendAllText(_path, line.ToString(), Encoding.UTF8);
            }
            catch { /* disk full / locked — drop the line */ }
        }
    }

    static void Roll()
    {
        // island.log → island.1.log → island.2.log (oldest dropped): 3 files in total.
        for (int i = Keep - 1; i >= 1; i--)
        {
            var src = i == 1 ? _path! : Numbered(i - 1);
            var dst = Numbered(i);
            if (File.Exists(dst)) File.Delete(dst);
            if (File.Exists(src)) File.Move(src, dst);
        }
    }

    static string Numbered(int i) => Path.ChangeExtension(_path!, null) + "." + i + ".log";
}
