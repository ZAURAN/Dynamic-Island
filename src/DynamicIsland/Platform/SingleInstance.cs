using System.Security.Cryptography;
using System.Text;

namespace DynamicIsland.Platform;

/// <summary>Named-mutex single instance. Keep the object alive for the process lifetime.</summary>
public sealed class SingleInstance : IDisposable
{
    Mutex? _mutex;

    /// <summary><c>Local\DynamicIsland.Singleton</c>, or <c>Local\DynamicIsland.&lt;sha1(dataDir)[..8]&gt;</c> for sandboxed runs.</summary>
    public static string NameFor(string? sandboxDataDir)
    {
        if (sandboxDataDir == null) return @"Local\DynamicIsland.Singleton";
        var hash = SHA1.HashData(Encoding.UTF8.GetBytes(sandboxDataDir.TrimEnd('\\', '/').ToLowerInvariant()));
        return @"Local\DynamicIsland." + Convert.ToHexString(hash)[..8].ToLowerInvariant();
    }

    public bool TryAcquire(string name)
    {
        var m = new Mutex(true, name, out bool created);
        if (!created)
        {
            try { created = m.WaitOne(0); }               // abandoned by a crashed instance → ours now
            catch (AbandonedMutexException) { created = true; }
        }
        if (!created) { m.Dispose(); return false; }
        _mutex = m;
        return true;
    }

    public void Dispose()
    {
        try { _mutex?.ReleaseMutex(); } catch { }
        _mutex?.Dispose();
        _mutex = null;
    }
}
