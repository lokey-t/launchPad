using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace LaunchPad.Services;

public static class InternetShortcutIconService
{
    public static string ReadUrl(string shortcut)
    {
        try
        {
            if (!File.Exists(shortcut) || new FileInfo(shortcut).Length > 128 * 1024) return null;
            using var reader = new StreamReader(shortcut, Encoding.UTF8, true);
            bool section = false;
            while (reader.ReadLine() is string raw)
            {
                var line = raw.Trim();
                if (line.StartsWith('[')) { section = line.Equals("[InternetShortcut]", StringComparison.OrdinalIgnoreCase); continue; }
                int separator = line.IndexOf('=');
                if (!section || separator < 0 || !line[..separator].Trim().Equals("URL", StringComparison.OrdinalIgnoreCase)) continue;
                var value = line[(separator + 1)..].Trim();
                return !value.Any(char.IsControl) && Uri.TryCreate(value, UriKind.Absolute, out var uri) ? uri.AbsoluteUri : null;
            }
        }
        catch { }
        return null;
    }

    public static string PreserveIcon(string shortcut)
    {
        try
        {
            if (TryLoad(shortcut) is not BitmapSource bitmap) return null;
            var encoder = new PngBitmapEncoder(); encoder.Frames.Add(BitmapFrame.Create(bitmap));
            using var buffer = new MemoryStream(); encoder.Save(buffer);
            var bytes = buffer.ToArray();
            var hash = Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(bytes));
            var directory = Path.Combine(ConfigService.DataDirectory, "Icons");
            Directory.CreateDirectory(directory);
            var destination = Path.Combine(directory, "url-" + hash + ".png");
            if (!File.Exists(destination)) File.WriteAllBytes(destination, bytes);
            return destination;
        }
        catch { return null; }
    }

    public static (string Path, int Index)? ReadLocation(string shortcut)
    {
        if (!File.Exists(shortcut) || new FileInfo(shortcut).Length > 128 * 1024) return null;
        string icon = null; int index = 0; bool section = false;
        using var reader = new StreamReader(shortcut, Encoding.UTF8, true);
        while (reader.ReadLine() is string raw)
        {
            var line = raw.Trim();
            if (line.StartsWith('[')) { section = line.Equals("[InternetShortcut]", StringComparison.OrdinalIgnoreCase); continue; }
            if (!section || line.StartsWith(';')) continue;
            int separator = line.IndexOf('='); if (separator < 0) continue;
            string key = line[..separator].Trim(), value = line[(separator + 1)..].Trim();
            if (key.Equals("IconFile", StringComparison.OrdinalIgnoreCase)) icon = value.Trim('"');
            else if (key.Equals("IconIndex", StringComparison.OrdinalIgnoreCase)) int.TryParse(value, out index);
        }
        if (string.IsNullOrWhiteSpace(icon)) return null;
        icon = Environment.ExpandEnvironmentVariables(icon);
        // Only load local icon resources. A web shortcut must never trigger a remote icon download.
        if (icon.StartsWith(@"\") || (Uri.TryCreate(icon, UriKind.Absolute, out var uri) && !uri.IsFile)) return null;
        if (Uri.TryCreate(icon, UriKind.Absolute, out var fileUri) && fileUri.IsFile) icon = fileUri.LocalPath;
        if (icon.StartsWith(@"\")) return null;
        icon = Path.GetFullPath(icon, Path.GetDirectoryName(Path.GetFullPath(shortcut))!);
        return (icon, index);
    }
    public static ImageSource TryLoad(string shortcut)
    {
        try
        {
            var location = ReadLocation(shortcut);
            if (location == null || !File.Exists(location.Value.Path)) return null;
            var (path,index) = location.Value;
            if (Path.GetExtension(path).Equals(".ico", StringComparison.OrdinalIgnoreCase))
                return IconService.LoadCustomImage(path);
            var large = new IntPtr[1]; var small = new IntPtr[1];
            try
            {
                ExtractIconEx(path, index, large, small, 1);
                IntPtr handle = large[0] != IntPtr.Zero ? large[0] : small[0];
                if (handle == IntPtr.Zero) return null;
                var image = Imaging.CreateBitmapSourceFromHIcon(handle, Int32Rect.Empty, BitmapSizeOptions.FromEmptyOptions());
                image.Freeze(); return image;
            }
            finally
            {
                if (large[0] != IntPtr.Zero) NativeMethods.DestroyIcon(large[0]);
                if (small[0] != IntPtr.Zero && small[0] != large[0]) NativeMethods.DestroyIcon(small[0]);
            }
        }
        catch { return null; }
    }
    [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    [DllImport("shell32.dll", EntryPoint="ExtractIconExW", CharSet=CharSet.Unicode)]
    private static extern uint ExtractIconEx(string file, int index, IntPtr[] large, IntPtr[] small, uint count);
}
