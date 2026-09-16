namespace LaunchPad.Models;

public class ThemeProfile
{
    [System.Text.Json.Serialization.JsonExtensionData]
    public Dictionary<string, System.Text.Json.JsonElement> Extra { get; set; }
    public string SourceVersion { get; set; }
    public string Name { get; set; } = "自定义";
    public string BaseTheme { get; set; } = "Light";
    public string Material { get; set; } = "Solid";
    public bool? OverrideMaterial { get; set; }
    public string Accent { get; set; } = "#2E6D99";
    public string Surface { get; set; } = "#FFFFFF";
    public string Text { get; set; } = "#1F2328";
    public bool OverrideColors { get; set; } = true;
    public bool OverrideBackground { get; set; } = true;
    public string BackgroundPath { get; set; }
    public double BackgroundDim { get; set; } = .35;
    public double GlassBlurStrength { get; set; } = -1;
    public double GlassColorDepth { get; set; } = .7;
    public double GlassOpacity { get; set; } = -1;
    public bool OverrideIcons { get; set; }
    public string IconBackground { get; set; } = "#FFFFFF";
    public double IconOpacity { get; set; } = 0;
    public string IconBorderMode { get; set; } = "None";
    public string IconFallbackMode { get; set; } = "None";
    public string IconBorderColor { get; set; } = "#FFFFFF";
    public double IconBorderWidth { get; set; } = 1;
    public double IconShadowDirection { get; set; } = 270;
    public double IconShadowDepth { get; set; } = 3;
    public double IconShadowStrength { get; set; } = .3;
    public Dictionary<string, IconEffectOptions> IconEffects { get; set; } = new();
    public ThemeProfile Copy() { var copy=(ThemeProfile)MemberwiseClone(); copy.IconEffects=IconEffects?.ToDictionary(p=>p.Key,p=>p.Value?.Copy())??new(); copy.Extra=Extra?.ToDictionary(p=>p.Key,p=>p.Value.Clone()); return copy; }
}

public sealed class IconEffectOptions
{
    [System.Text.Json.Serialization.JsonExtensionData]
    public Dictionary<string, System.Text.Json.JsonElement> Extra {get;set;}
    public double Strength {get;set;}=1;
    public double BorderScale {get;set;}=1;
    public double Speed {get;set;}=1;
    public IconEffectOptions Copy(){var copy=(IconEffectOptions)MemberwiseClone();copy.Extra=Extra?.ToDictionary(p=>p.Key,p=>p.Value.Clone());return copy;}
}
