using System.IO;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using LaunchPad.Controls;
namespace LaunchPad.Services;

public static class PluginPageStorage
{
    private static readonly HashSet<PluginCategoryPage> Pages = new();
    public static void Register(PluginCategoryPage page) => Pages.Add(page);
    public static void Unregister(PluginCategoryPage page) => Pages.Remove(page);
    public static async Task CaptureAsync()
    {
        foreach (var page in Pages.ToArray()) await page.CaptureStorageAsync();
    }
    public static string PathFor(string plugin, string origin, bool pending = false) => Path.Combine(
        PluginBackupStorage.Root, "WebProfiles", plugin, pending ? "LaunchPadRestore" : "LaunchPadStorage",
        Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(origin))) + ".json");
    public static void Write(string plugin, string origin, string json)
    {
        if (Encoding.UTF8.GetByteCount(json) > 16 * 1024 * 1024) throw new IOException("Page storage snapshot exceeds 16 MB.");
        var path = PathFor(plugin, origin); Directory.CreateDirectory(Path.GetDirectoryName(path));
        if (File.Exists(path) && File.ReadAllText(path) == json) return;
        var temp = path + ".tmp";
        try { File.WriteAllText(temp, json); File.Move(temp, path, true); }
        finally { if (File.Exists(temp)) File.Delete(temp); }
    }
    public static string RestoreScript(string path, string origin)
    {
        if (new FileInfo(path).Length > 16 * 1024 * 1024) throw new IOException("Oversized page storage snapshot.");
        using var json = JsonDocument.Parse(File.ReadAllText(path));
        var entries = json.RootElement.GetProperty("entries").Deserialize<string[][]>();
        if (entries == null || entries.Any(e => e == null || e.Length != 2 || e.Any(v => v == null)))
            throw new InvalidDataException("Invalid page storage snapshot.");
        return "if(location.origin===" + JsonSerializer.Serialize(origin) + "){localStorage.clear();for(const [k,v] of " +
            JsonSerializer.Serialize(entries) + ")localStorage.setItem(k,v);}";
    }
}
