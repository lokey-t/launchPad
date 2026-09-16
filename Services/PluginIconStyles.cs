using LaunchPad.Plugins;
namespace LaunchPad.Services;
public sealed record AvailableIconStyle(string Mode,string Name,string Renderer,string PluginName,IconEffectDefinition Effect);
/// <summary>Only enabled, validated declarations are exposed to the renderer. No plugin code runs in the UI process.</summary>
public sealed class PluginIconStyles
{
    private static readonly Lazy<PluginIconStyles> Shared=new(()=>new());
    public static PluginIconStyles Current=>Shared.Value;
    private AvailableIconStyle[] _styles=Array.Empty<AvailableIconStyle>();
    public IReadOnlyList<AvailableIconStyle> Styles=>Volatile.Read(ref _styles);
    public event EventHandler Changed;
    private PluginIconStyles(){PluginService.Current.Changed+=Reload;Reload();}
    private void Reload()
    {
        var styles=PluginService.Current.List().Where(p=>p.State.Enabled).SelectMany(p=>p.Manifest.IconStyles.Select(s=>new AvailableIconStyle($"plugin:{p.Manifest.Id}:{s.Id}",s.Name,s.Renderer,p.Manifest.Name,s.Effect))).ToArray();
        Volatile.Write(ref _styles,styles);Changed?.Invoke(this,EventArgs.Empty);
    }
    public AvailableIconStyle Find(string mode)=>Styles.FirstOrDefault(s=>s.Mode==mode);
    public bool IsNeumorphic(string mode)=>Styles.Any(s=>s.Mode==mode&&s.Renderer=="Neumorphic");
}
