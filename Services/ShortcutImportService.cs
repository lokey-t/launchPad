using System.IO;
using LaunchPad.Models;
namespace LaunchPad.Services;
public static class ShortcutImportService
{
    public static bool SameTarget(string left, string right)
    {
        string Resolve(string value) => value?.EndsWith(".url", StringComparison.OrdinalIgnoreCase) == true
            ? InternetShortcutIconService.ReadUrl(value) ?? value : value;
        left = Resolve(left); right = Resolve(right);
        bool url = Uri.TryCreate(left, UriKind.Absolute, out var a) && !a.IsFile;
        if (url && Uri.TryCreate(right, UriKind.Absolute, out var b) && !b.IsFile)
            return string.Equals(a.AbsoluteUri, b.AbsoluteUri, StringComparison.Ordinal);
        if (string.Equals(left, right, StringComparison.OrdinalIgnoreCase)) return true;
        if (left?.EndsWith(".lnk", StringComparison.OrdinalIgnoreCase) == true && right?.EndsWith(".lnk", StringComparison.OrdinalIgnoreCase) == true)
        {
            try
            {
                var aFile = new FileInfo(left); var bFile = new FileInfo(right);
                if (aFile.Exists && bFile.Exists && aFile.Length == bFile.Length && aFile.Length <= 4 * 1024 * 1024)
                    return File.ReadAllBytes(left).AsSpan().SequenceEqual(File.ReadAllBytes(right));
            }
            catch { }
        }
        return false;
    }
    public static AppItem Create(string path,bool resolve)
    {
        var original=Path.GetFullPath(path);
        var item=new AppItem { Path=original,Name=Path.GetFileNameWithoutExtension(original),AddedAt=DateTimeOffset.UtcNow };
        if (Directory.Exists(original))
        {
            item.Name=Path.GetFileName(Path.TrimEndingDirectorySeparator(original));
            if (string.IsNullOrEmpty(item.Name)) item.Name=original;
            return item;
        }
        if (original.EndsWith(".url", StringComparison.OrdinalIgnoreCase))
        {
            var url = InternetShortcutIconService.ReadUrl(original);
            if (url == null) throw new InvalidDataException("快捷方式中没有有效的 URL。");
            item.Path = url;
            item.CustomIconPath = InternetShortcutIconService.PreserveIcon(original);
            return item;
        }
        if (original.EndsWith(".lnk", StringComparison.OrdinalIgnoreCase))
        {
            if (new FileInfo(original).Length > 4 * 1024 * 1024) throw new InvalidDataException("快捷方式文件过大。");
            var bytes = File.ReadAllBytes(original);
            var hash = Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(bytes));
            var directory = Path.Combine(ConfigService.DataDirectory, "Shortcuts");
            Directory.CreateDirectory(directory);
            var destination = Path.Combine(directory, hash + ".lnk");
            if (!File.Exists(destination)) File.WriteAllBytes(destination, bytes);
            item.Path = destination;
        }
        // Keep .lnk launch semantics (arguments, working directory and Shell options) inside the shortcut.
        // The legacy resolve argument is retained for source compatibility and no longer changes imports.
        return item;
    }
}
