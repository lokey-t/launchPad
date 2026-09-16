using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;

namespace LaunchPad.Services;

internal static class ThemePreviewIcons
{
    private static readonly Dictionary<string, BitmapImage> Sources = new();

    public static Image Create(string asset, double size)
    {
        if (!Sources.TryGetValue(asset, out var source))
        {
            source = new BitmapImage();
            source.BeginInit();
            source.UriSource = new Uri("pack://application:,,,/LaunchPad;component/Assets/ThemePreview/" + asset + ".png");
            source.DecodePixelWidth = 192;
            source.CacheOption = BitmapCacheOption.OnLoad;
            source.EndInit();
            source.Freeze();
            Sources.Add(asset, source);
        }
        var image = new Image { Source = source, Width = size, Height = size, Stretch = Stretch.Uniform };
        RenderOptions.SetBitmapScalingMode(image, BitmapScalingMode.HighQuality);
        return image;
    }
}
