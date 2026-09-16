using LaunchPad.Models;
namespace LaunchPad.Services;

public static class ThemePluginCompatibility
{
    public static string Dependency(ThemeProfile theme)
    {
        var parts = theme.IconBorderMode?.Split(':');
        return parts is { Length: 3 } && parts[0] == "plugin" ? parts[1] : null;
    }

    public static void SelectMode(ThemeProfile theme, string mode)
    {
        if (mode.StartsWith("plugin:") && theme.IconBorderMode is "None" or "Line" or "Shadow")
            theme.IconFallbackMode = theme.IconBorderMode;
        theme.IconBorderMode = mode;
    }

    public static string VisibleMode(ThemeProfile theme) =>
        Dependency(theme) != null && PluginIconStyles.Current.Find(theme.IconBorderMode) == null
            ? theme.IconFallbackMode is "Line" or "Shadow" ? theme.IconFallbackMode : "None"
            : theme.IconBorderMode;

    public static ThemeProfile ChangePalette(ThemeProfile source, ThemeProfile palette)
    {
        var result = source.Copy();
        result.BaseTheme = palette.BaseTheme; result.Name = palette.Name;
        result.Surface = palette.Surface; result.Text = palette.Text; result.Accent = palette.Accent;
        return result;
    }
}
