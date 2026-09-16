using LaunchPad.Plugins;
using LaunchPad.Services;
namespace LaunchPad;
public partial class App
{
    private readonly List<int> _pluginHotkeyIds=new();
    private bool _hotkeysSuspended;
    public Dictionary<string,string> PluginHotkeyErrors {get;}=new();
    public void RegisterPluginHotkeys()
    {
        if(_hotkey==null||_hotkeysSuspended)return;
        foreach(var id in _pluginHotkeyIds)_hotkey.Unregister(id);_pluginHotkeyIds.Clear();PluginHotkeyErrors.Clear();
        int index=0;
        foreach(var plugin in PluginService.Current.List().Where(p=>p.State.Enabled&&p.Manifest.SupportsHotkey&&p.State.HotkeyKey!=0))
        {
            if(index>=16000)break;int id=0x5000+index++;string pluginId=plugin.Manifest.Id;
            if(_hotkey.Register(id,plugin.State.HotkeyModifiers,plugin.State.HotkeyKey,()=>Dispatcher.Invoke(()=>_mainWindow?.OpenPluginFromHotkey(pluginId))))_pluginHotkeyIds.Add(id);
            else PluginHotkeyErrors[pluginId]=AppLanguage.T("快捷键已被占用，请修改组合键。");
        }
    }
    private void PluginsChanged()
    {
        if(Dispatcher.HasShutdownStarted)return;
        Dispatcher.BeginInvoke(new Action(()=>{if(_isQuitting)return;BackupService.ScheduleAutomatic(Config);RegisterPluginHotkeys();RefreshPluginDock();_settingsWindow?.RefreshPluginHotkeys();_settingsWindow?.RefreshCategoryPageOption();}));
    }
}
