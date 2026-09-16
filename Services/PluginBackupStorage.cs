using System.IO;
using System.Security.Cryptography;
using System.Text;
namespace LaunchPad.Services;

/// <summary>Versioned, passive plugin files. Restoring a snapshot never runs an installer or plugin.</summary>
public static class PluginBackupStorage
{
    public static string Root => Path.Combine(ConfigService.DataDirectory, "Plugins");
    private static readonly HashSet<string> CacheDirectories = new(StringComparer.OrdinalIgnoreCase)
        { "Cache", "Code Cache", "GPUCache", "DawnCache", "ShaderCache", "GrShaderCache", "Crashpad", "BrowserMetrics" };

    public static string SafeRelative(string path)
    {
        var parts = path.Split('/');
        if (parts.Length < 2 || parts[0] is not ("Packages" or "Data" or "WebProfiles") ||
            parts.Any(p => string.IsNullOrWhiteSpace(p) || p is "." or ".." || p.EndsWith('.') || p.EndsWith(' ') ||
                p.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0 ||
                System.Text.RegularExpressions.Regex.IsMatch(p, @"^(CON|PRN|AUX|NUL|COM[0-9]|LPT[0-9])(\.|$)", System.Text.RegularExpressions.RegexOptions.IgnoreCase)))
            throw new InvalidDataException("Invalid plugin backup path.");
        return path;
    }

    private static IEnumerable<string> Walk(string root)
    {
        if ((File.GetAttributes(root) & FileAttributes.ReparsePoint) != 0) throw new IOException("Linked plugin backup directory.");
        foreach (var path in Directory.EnumerateFileSystemEntries(root))
        {
            if ((File.GetAttributes(path) & FileAttributes.ReparsePoint) != 0) throw new IOException("Linked plugin backup file.");
            var relative = Path.GetRelativePath(Root, path).Replace('\\', '/');
            bool browser = relative.StartsWith("WebProfiles/");
            if (Directory.Exists(path))
            {
                if (browser && CacheDirectories.Contains(Path.GetFileName(path))) continue;
                foreach (var child in Walk(path)) yield return child;
            }
            else if ((!browser || new[] { "/Local Storage/", "/IndexedDB/", "/File System/", "/WebStorage/", "/LaunchPadStorage/" }.Any(part => relative.Contains(part, StringComparison.Ordinal))) &&
                !(browser && (Path.GetFileName(path) is "LOCK" or "lockfile" or "SingletonLock" or "SingletonCookie" or "SingletonSocket")))
                yield return path;
        }
    }

    private static SortedDictionary<string, string> Inventory()
    {
        var result = new SortedDictionary<string, string>(StringComparer.Ordinal);
        if (!Directory.Exists(Root)) return result;
        if ((File.GetAttributes(Root) & FileAttributes.ReparsePoint) != 0) throw new IOException("Linked plugin root.");
        foreach (string area in new[] { "Packages", "Data", "WebProfiles" })
        {
            string directory = Path.Combine(Root, area);
            if (!Directory.Exists(directory)) continue;
            foreach (var path in Walk(directory))
            {
                var file = new FileInfo(path);
                result.Add(SafeRelative(Path.GetRelativePath(Root, path).Replace('\\', '/')), $"{file.Length}:{file.LastWriteTimeUtc.Ticks}");
                if (result.Count > 50000) throw new IOException("Too many plugin backup files.");
            }
        }
        return result;
    }

    public static string Signature() => string.Join("\n", Inventory().Select(p => p.Key + ":" + p.Value));
    public static Dictionary<string, byte[]> Capture()
    {
        var before = Inventory(); var files = new Dictionary<string, byte[]>(); long total = 0;
        foreach (var item in before)
        {
            string path = Path.Combine(Root, item.Key);
            long size = new FileInfo(path).Length;
            if (size > 512L * 1024 * 1024 - total) throw new IOException("Plugin backup exceeds 512 MB.");
            // Browser databases keep handles open. Verify bytes and the entire inventory before accepting the snapshot.
            using var input = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            using var output = new MemoryStream(); input.CopyTo(output);
            total += output.Length;
            if (total > 512L * 1024 * 1024) throw new IOException("Plugin backup exceeds 512 MB.");
            files.Add(item.Key, output.ToArray());
        }
        foreach (var pair in files)
        {
            using var input = new FileStream(Path.Combine(Root, pair.Key), FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            if (!SHA256.HashData(input).SequenceEqual(SHA256.HashData(pair.Value)))
                throw new IOException(AppLanguage.T("插件数据正在写入，本次备份将稍后重试。"));
        }
        if (!before.SequenceEqual(Inventory())) throw new IOException(AppLanguage.T("插件数据正在写入，本次备份将稍后重试。"));
        return files;
    }

    public static string Fingerprint(Dictionary<string, byte[]> files)
    {
        using var hash = IncrementalHash.CreateHash(HashAlgorithmName.SHA256);
        foreach (var pair in files.OrderBy(p => p.Key, StringComparer.Ordinal))
        { hash.AppendData(Encoding.UTF8.GetBytes(pair.Key + "\0")); hash.AppendData(SHA256.HashData(pair.Value)); }
        return Convert.ToHexString(hash.GetHashAndReset());
    }

    // The caller must stop workers and release WebViews first. Rename failure leaves the old tree intact.
    public static void Replace(Dictionary<string, byte[]> files, Action commit)
    {
        var stage = Path.Combine(ConfigService.DataDirectory, "PluginRestore-" + Guid.NewGuid().ToString("N"));
        var rollback = Path.Combine(ConfigService.DataDirectory, "PluginRollback-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(stage);
        bool moved = false, installed = false;
        try
        {
            foreach (var pair in files)
            {
                var destination = Path.Combine(stage, SafeRelative(pair.Key));
                Directory.CreateDirectory(Path.GetDirectoryName(destination)); File.WriteAllBytes(destination, pair.Value);
            }
            foreach (var pair in files.Where(p => p.Key.StartsWith("WebProfiles/") && p.Key.Contains("/LaunchPadStorage/")))
            {
                var pending = Path.Combine(stage, pair.Key.Replace("/LaunchPadStorage/", "/LaunchPadRestore/"));
                Directory.CreateDirectory(Path.GetDirectoryName(pending)); File.WriteAllBytes(pending, pair.Value);
            }
            if (Directory.Exists(Root)) { _ = Inventory(); Directory.Move(Root, rollback); moved = true; }
            Directory.Move(stage, Root); installed = true;
            commit();
        }
        catch
        {
            if (installed) Directory.Move(Root, stage);
            if (moved) Directory.Move(rollback, Root);
            throw;
        }
        finally
        {
            // Only private freshly-created staging trees are removed; old rollback data remains recoverable.
            if (Directory.Exists(stage)) Directory.Delete(stage, true);
        }
        if (moved) { try { Directory.Delete(rollback, true); } catch (IOException) { } }
    }
}
