using System.IO;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using LaunchPad.Models;

namespace LaunchPad.Services;

/// <summary>应用/文件图标提取与缓存（SHGetFileInfo，32px 大图标）。</summary>
public static class IconService
{
    private static readonly ImageSource DirectoryIcon = CreateDirectoryIcon();
    private static readonly Dictionary<string, ImageSource> Cache = new(StringComparer.OrdinalIgnoreCase);
    private static readonly SemaphoreSlim IconGate = new(2, 2);
    private static readonly Dictionary<(string Path, string Custom), Task<ImageSource>> Pending = new();
    public static Task<ImageSource> GetIconAsync(string path, string customIconPath = null)
    {
        var key = (path, customIconPath);
        lock (Pending)
        {
            if (Pending.TryGetValue(key, out var pending)) return pending;
            var work = Task.Run(async () =>
            {
                await IconGate.WaitAsync().ConfigureAwait(false);
                try { return GetIcon(new AppItem { Path = path, CustomIconPath = customIconPath }); }
                finally { IconGate.Release(); }
            });
            Pending[key] = work;
            _ = work.ContinueWith(_ => { lock (Pending) Pending.Remove(key); }, TaskScheduler.Default);
            return work;
        }
    }
    private static void Store(string key, ImageSource image)
    {
        lock (Cache)
        {
            if (!Cache.ContainsKey(key) && Cache.Count >= 1024) Cache.Remove(Cache.Keys.First());
            Cache[key] = image;
        }
    }

    /// <summary>取图标：.lnk 先解析目标再取目标图标；文件不存在时回退为系统默认图标。</summary>
    public static ImageSource GetIcon(AppEntry entry)
    {
        if (entry is AppItem custom && !string.IsNullOrEmpty(custom.CustomIconPath))
        {
            try { return LoadCustomImage(custom.CustomIconPath); }
            catch { /* Missing user image: keep the application usable with its original icon. */ }
        }
        var path = (entry as AppItem)?.Path;
        if (entry is AppFolder) path = "::folder::";
        return GetIcon(path);
    }

    public static ImageSource LoadCustomImage(string path)
    {
        string key = "custom:" + path;
        lock (Cache) { if (Cache.TryGetValue(key, out var found)) return found; }
        var image = new BitmapImage();
        image.BeginInit();
        image.CacheOption = BitmapCacheOption.OnLoad;
        image.DecodePixelWidth = 128;
        image.UriSource = new Uri(Path.GetFullPath(path));
        image.EndInit();
        image.Freeze();
        Store(key, image);
        return image;
    }

    public static string ImportCustomImage(string path)
    {
        LoadCustomImage(path); // Validate before modifying the saved entry.
        var directory = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "LaunchPad", "Icons");
        Directory.CreateDirectory(directory);
        var destination = Path.Combine(directory, Guid.NewGuid().ToString("N") + Path.GetExtension(path));
        File.Copy(path, destination);
        return destination;
    }

    public static ImageSource GetIcon(string path)
    {
        if (string.IsNullOrEmpty(path)) return null;
        // Steam game shortcuts store their game-specific .ico in IconFile, not in the URL handler.
        // Recheck the reference so a restored shortcut/icon recovers without restarting the app.
        if (path.EndsWith(".url", StringComparison.OrdinalIgnoreCase))
            return InternetShortcutIconService.TryLoad(path) ?? Extract(path);
        lock (Cache)
        {
            if (Cache.TryGetValue(path, out var hit)) return hit;
        }

        var icon = Extract(path);
        Store(path, icon);
        return icon;
    }

    private static readonly Dictionary<string, ImageSource> SystemCache = new(StringComparer.OrdinalIgnoreCase);
    private static readonly SemaphoreSlim SystemIconGate = new(1, 1);

    // Keep Shell work off the UI thread; use the original path so folder and shortcut custom icons survive.
    public static async Task<ImageSource> GetSystemIconAsync(string path, CancellationToken cancellationToken)
    {
        await SystemIconGate.WaitAsync(cancellationToken);
        try
        {
            cancellationToken.ThrowIfCancellationRequested();
            if (SystemCache.TryGetValue(path, out var cached)) return cached;
            var image = await Task.Run(() => ExtractSystemIcon(path), cancellationToken);
            cancellationToken.ThrowIfCancellationRequested();
            if (SystemCache.Count >= 512) SystemCache.Clear();
            if (image != null) SystemCache[path] = image;
            return image;
        }
        finally { SystemIconGate.Release(); }
    }

    private static ImageSource ExtractSystemIcon(string path)
    {
        var info = new NativeMethods.SHFILEINFO();
        try
        {
            if (path.EndsWith(".url", StringComparison.OrdinalIgnoreCase) && InternetShortcutIconService.TryLoad(path) is ImageSource shortcutIcon)
                return shortcutIcon;
            NativeMethods.SHGetFileInfo(path, 0, ref info, (uint)Marshal.SizeOf(info),
                NativeMethods.SHGFI_ICON | NativeMethods.SHGFI_LARGEICON);
            if (info.hIcon == IntPtr.Zero) return null;
            var image = Imaging.CreateBitmapSourceFromHIcon(info.hIcon, Int32Rect.Empty, BitmapSizeOptions.FromEmptyOptions());
            image.Freeze();
            return image;
        }
        catch { return null; }
        finally { if (info.hIcon != IntPtr.Zero) NativeMethods.DestroyIcon(info.hIcon); }
    }

    private static ImageSource CreateDirectoryIcon()
    {
        // Vector artwork stays crisp at every icon size and is composed inside the existing themed tile.
        var drawing = new DrawingGroup();
        using (var dc = drawing.Open())
        {
            var rear = new LinearGradientBrush(Color.FromRgb(107,196,255), Color.FromRgb(42,130,233), 90);
            dc.DrawGeometry(rear, null, Geometry.Parse("M 8,22 Q 8,16 14,16 L 29,16 Q 32,16 35,20 L 38,24 L 51,24 Q 56,24 56,29 L 56,48 Q 56,53 51,53 L 13,53 Q 8,53 8,48 Z"));
            dc.DrawRoundedRectangle(new SolidColorBrush(Color.FromRgb(225,244,255)), null, new Rect(13,26,38,21), 3,3);
            var front = new LinearGradientBrush(Color.FromRgb(94,186,255), Color.FromRgb(24,111,224), 90);
            dc.DrawRoundedRectangle(front, new Pen(new SolidColorBrush(Color.FromArgb(95,255,255,255)),.7), new Rect(7,30,50,26), 5,5);
            var mark = new SolidColorBrush(Color.FromArgb(230,255,255,255));
            foreach (var rect in new[]{new Rect(25,37,6,6),new Rect(33,37,6,6),new Rect(25,45,6,6),new Rect(33,45,6,6)})
                dc.DrawRoundedRectangle(mark,null,rect,.7,.7);
            // Stable transparent bounds keep alignment identical in the grid, folder previews and drag image.
            dc.DrawRectangle(Brushes.Transparent,null,new Rect(0,0,64,64));
        }
        drawing.Freeze();
        var image = new DrawingImage(drawing);
        image.Freeze();
        return image;
    }

    private static ImageSource Extract(string path)
    {
        try
        {
            // .lnk 快捷方式：优先解析目标后取目标图标，更贴近"应用本身"的图标
            var target = path;
            if (path.EndsWith(".lnk", StringComparison.OrdinalIgnoreCase) && File.Exists(path) && ExtractSystemIcon(path) is ImageSource shortcutIcon)
                return shortcutIcon;
            if (path.EndsWith(".lnk", StringComparison.OrdinalIgnoreCase))
            {
                var resolved = NativeMethods.ResolveLnkTarget(path);
                if (!string.IsNullOrEmpty(resolved) && !resolved.Equals(path, StringComparison.OrdinalIgnoreCase))
                    target = resolved;
            }

            // Filesystem folders (including resolved shortcuts) are not ordinary files.
            // Draw locally so restricted folders and Shell namespace folders cannot lose their icon.
            if (path == "::folder::" || Directory.Exists(target) ||
                target.StartsWith("::{", StringComparison.OrdinalIgnoreCase) ||
                target.StartsWith("shell:", StringComparison.OrdinalIgnoreCase)) return DirectoryIcon;
            var info = new NativeMethods.SHFILEINFO();
            var flags = NativeMethods.SHGFI_ICON | NativeMethods.SHGFI_LARGEICON;
            if (!File.Exists(target))
                flags |= NativeMethods.SHGFI_USEFILEATTRIBUTES;

            var hIcon = NativeMethods.SHGetFileInfo(
                target,
                NativeMethods.FILE_ATTRIBUTE_NORMAL,
                ref info,
                (uint)Marshal.SizeOf(info),
                flags);

            if (info.hIcon != IntPtr.Zero)
            {
                try
                {
                    using var icon = System.Drawing.Icon.FromHandle(info.hIcon);
                    using var bmp = icon.ToBitmap();
                    return bmp.ToImageSource();
                }
                finally
                {
                    NativeMethods.DestroyIcon(info.hIcon);
                }
            }
        }
        catch
        {
            // 忽略：返回 null，UI 显示占位图标
        }
        return null;
    }
}

internal static class BitmapExtensions
{
    public static ImageSource ToImageSource(this System.Drawing.Bitmap bmp)
    {
        var hBitmap = bmp.GetHbitmap();
        try
        {
            var image = Imaging.CreateBitmapSourceFromHBitmap(
                hBitmap, IntPtr.Zero, Int32Rect.Empty, BitmapSizeOptions.FromEmptyOptions());
            image.Freeze();
            return image;
        }
        finally
        {
            NativeMethods.DeleteObject(hBitmap);
        }
    }
}
