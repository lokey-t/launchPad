using System.Windows;
using System.Windows.Controls;
using LaunchPad.Plugins;
using LaunchPad.Services;
namespace LaunchPad;
public partial class SettingsWindow
{
    public void RefreshPluginHotkeys()
    {
        if(PluginHotkeyRows==null)return;PluginHotkeyRows.Children.Clear();
        var plugins=PluginService.Current.List().Where(p=>p.Manifest.SupportsHotkey).ToList();
        if(plugins.Count==0){PluginHotkeyRows.Children.Add(PluginText(AppLanguage.T("暂无支持快捷键的插件。"),true));return;}
        foreach(var plugin in plugins)
        {
            var content=new StackPanel();var row=new DockPanel();
            var actions=new StackPanel{Orientation=Orientation.Horizontal};DockPanel.SetDock(actions,Dock.Right);row.Children.Add(actions);
            var modify=new Button{Content=AppLanguage.T(plugin.State.HotkeyKey==0?"添加快捷键":"修改快捷键"),Padding=new Thickness(10,6,10,6),Margin=new Thickness(8,0,0,0)};modify.Click+=(_,_)=>ModifyPluginHotkey(plugin);actions.Children.Add(modify);
            var clear=new Button{Content=AppLanguage.T("删除快捷键"),Padding=new Thickness(10,6,10,6),Margin=new Thickness(6,0,0,0),IsEnabled=plugin.State.HotkeyKey!=0};clear.Click+=(_,_)=>PluginOperation(()=>{PluginService.Current.SetHotkey(plugin.Manifest.Id,0,0);_app.RegisterPluginHotkeys();RefreshPluginHotkeys();});actions.Children.Add(clear);
            var name=new StackPanel();name.Children.Add(PluginText(plugin.Manifest.Name));name.Children.Add(PluginText(plugin.State.HotkeyKey==0?AppLanguage.T("未设置快捷键"):MainWindow.FormatHotkey(plugin.State.HotkeyModifiers,plugin.State.HotkeyKey),true));row.Children.Add(name);content.Children.Add(row);
            if(!plugin.State.Enabled)content.Children.Add(PluginText(AppLanguage.T("启用插件后快捷键生效。"),true));
            if(_app.PluginHotkeyErrors.TryGetValue(plugin.Manifest.Id,out var error))content.Children.Add(PluginText(error,true));
            var card=new Border{CornerRadius=new CornerRadius(12),BorderThickness=new Thickness(1),Padding=new Thickness(12),Margin=new Thickness(0,0,0,8),Child=content};card.SetResourceReference(Border.BackgroundProperty,"SubPanelBgBrush");card.SetResourceReference(Border.BorderBrushProperty,"BorderBrush");PluginHotkeyRows.Children.Add(card);
        }
    }
    private bool PluginHotkeyConflict(int modifiers,int key,string except=null)
    {
        if(key==0)return false;
        var conflict=PluginService.Current.List().FirstOrDefault(p=>p.Manifest.Id!=except&&p.Manifest.SupportsHotkey&&p.State.HotkeyModifiers==modifiers&&p.State.HotkeyKey==key);
        if(conflict==null)return false;
        PromptDialog.Notify(this,AppLanguage.T("快捷键冲突"),string.Format(AppLanguage.T("该组合键已被插件“{0}”占用，请换一个。"),conflict.Manifest.Name));return true;
    }
    private void ModifyPluginHotkey(InstalledPlugin plugin)
    {
        _app.SuspendHotkeys();
        try
        {
            var captured=PromptDialog.CaptureHotkey(this,AppLanguage.T("设置插件快捷键"),plugin.Manifest.Name+"\n"+AppLanguage.T("按下组合键后打开插件主界面。"),plugin.State.HotkeyModifiers,plugin.State.HotkeyKey);
            if(captured==null)return;var(modifiers,key)=captured.Value;
            if(key!=0)
            {
                if((_app.Config.HotkeyModifiers==modifiers&&_app.Config.HotkeyKey==key)||_app.Config.Categories.Any(c=>c.HotkeyModifiers==modifiers&&c.HotkeyKey==key))
                {PromptDialog.Notify(this,AppLanguage.T("快捷键冲突"),AppLanguage.T("该组合键已被主界面或分类占用，请换一个。"));return;}
                if(PluginHotkeyConflict(modifiers,key,plugin.Manifest.Id))return;
                using var probe=new HotkeyService();if(!probe.Register(0x4FFF,modifiers,key,()=>{})){PromptDialog.Notify(this,AppLanguage.T("快捷键冲突"),AppLanguage.T("快捷键已被占用，请修改组合键。"));return;}
            }
            PluginService.Current.SetHotkey(plugin.Manifest.Id,modifiers,key);
        }
        catch(Exception ex){PromptDialog.Notify(this,AppLanguage.T("插件操作失败"),ex.Message);}
        finally{_app.ReRegisterHotkey();RefreshPluginHotkeys();}
    }
}
