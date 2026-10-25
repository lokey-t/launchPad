using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using LaunchPad.Plugins;
using LaunchPad.Services;

namespace LaunchPad;
public partial class MainWindow
{
    private void PluginDockSettings_Click(object sender, RoutedEventArgs e) { e.Handled = true; _app.OpenPluginSettings(); }

    private void PluginDockPress(object sender,System.Windows.Input.MouseButtonEventArgs e)=>PulsePluginButton((Button)sender);
    private void PluginDockKeyPress(object sender,System.Windows.Input.KeyEventArgs e){if(e.Key is System.Windows.Input.Key.Enter or System.Windows.Input.Key.Space)PulsePluginButton((Button)sender);}
    private void PulsePluginButton(Button button)
    {
        button.ApplyTemplate();if(button.Template.FindName("Pulse",button) is not Border pulse)return;
        double duration=MotionService.Duration(_app.Config,320);
        if(duration<=0)return;
        pulse.BeginAnimation(OpacityProperty,new System.Windows.Media.Animation.DoubleAnimation(.13,0,TimeSpan.FromMilliseconds(duration)){EasingFunction=MotionService.Easing(_app.Config)});
    }
    private void PluginRunningChanged()
    {
        if(Dispatcher.HasShutdownStarted)return;
        Dispatcher.BeginInvoke(new Action(()=>{if(RunningPluginCount!=null)RunningPluginCount.Text=PluginService.Current.RunningCount.ToString();}));
    }
    private static LaunchPad.Controls.PluginSvgIcon CreateDockIcon(string path=null,string id=null)
    {
        var icon=LaunchPad.Controls.PluginSvgIcon.Create(path,id);
        icon.Width=icon.Height=18;
        icon.Opacity=.6;
        return icon;
    }
    private string _dockSignature;
    public void RefreshPluginDock()
    {
        if (PluginDock == null) return;
        var plugins=PluginService.Current.List();bool any=plugins.Count>0;
        RunningPluginCount.Text=PluginService.Current.RunningCount.ToString();
        string signature=System.Text.Json.JsonSerializer.Serialize(plugins.Select(p=>new {p.Manifest.Id,p.Manifest.Name,p.Manifest.Version,p.Manifest.Icon,p.State.Enabled,p.State.Settings}));
        if (_dockSignature == signature) return;
        _dockSignature = signature;
        PluginManagerButton.Visibility=PluginDockScroll.Visibility=any?Visibility.Visible:Visibility.Collapsed;
        Grid.SetColumnSpan(StatusText,any?1:3);StatusText.Margin=any?new Thickness(0,0,12,0):new Thickness(0);
        PluginManagerIcon.Content=CreateDockIcon();
        RunningPluginCount.Text=PluginService.Current.RunningCount.ToString();
        PluginDock.Children.Clear();
        foreach (var plugin in plugins.Where(p => p.State.Enabled))
        {
            var button = new Button { Width = 34, Height = 34, Margin = new Thickness(3, 0, 3, 0), Padding = new Thickness(6), ToolTip = plugin.Manifest.Name,
                Style = (Style)FindResource("PluginDockButtonStyle"),Content=CreateDockIcon(PluginService.Current.GetIconPath(plugin.Manifest),plugin.Manifest.Id) };
            var menu=new ContextMenu();
            var disable=new MenuItem{Header=AppLanguage.T("禁用插件")};
            disable.Click+=(_,e)=>{e.Handled=true;try{PluginService.Current.SetEnabled(plugin.Manifest.Id,false);RefreshPluginDock();}catch(Exception ex){ShowToast(ex.Message);}};
            var remove=new MenuItem{Header=AppLanguage.T("删除插件")};
            remove.Click+=async(_,e)=>{e.Handled=true;if(!WithFeatureDialog(()=>PromptDialog.Confirm(this,AppLanguage.T("删除插件"),plugin.Manifest.Name+"\n\n"+AppLanguage.T("移除插件程序，保留独立设置与数据。"))))return;try{await PluginService.Current.UninstallAsync(plugin.Manifest.Id);RefreshPluginDock();}catch(Exception ex){ShowToast(AppLanguage.T("插件操作失败")+": "+ex.Message);}};
            menu.Items.Add(disable);menu.Items.Add(remove);
            menu.Opened+=(_,_)=>ThemeService.Apply(menu.Resources,ThemeService.Resolve(_app.Config,_activeTab?.Category),0);
            button.ContextMenu=menu;
            button.Click += (_, e) => { e.Handled = true; OpenPluginPanel(plugin); };
            PluginDock.Children.Add(button);
        }
    }

    public void OpenPluginFromHotkey(string id)
    {
        var plugin=PluginService.Current.List().FirstOrDefault(p=>p.Manifest.Id==id&&p.State.Enabled&&p.Manifest.SupportsHotkey);
        if(plugin==null)return;if(!plugin.Manifest.HasWindow)_app.ShowMain();OpenPluginPanel(plugin);
    }
    private readonly HashSet<string> _pluginWindows = new();
    private async void OpenPluginPanel(InstalledPlugin plugin)
    {
        if (plugin.Manifest.HasWindow)
        {
            if (!_pluginWindows.Add(plugin.Manifest.Id)) { ShowToast(AppLanguage.T("插件窗口已打开")); return; }
            try { await PluginService.Current.Invoke(plugin.Manifest.Id, new LaunchPad.PluginSdk.Request { Method = "window", WindowTheme = ThemeService.Resolve(_app.Config, _activeTab?.Category).BaseTheme }); }
            catch (Exception ex) { ShowToast(AppLanguage.T("插件操作失败") + ": " + ex.Message); }
            finally { _pluginWindows.Remove(plugin.Manifest.Id); RefreshPluginDock(); }
            return;
        }
        WithFeatureDialog(() =>
        {
            var manifest = plugin.Manifest;
            var window = new Window { Owner = this, Title = manifest.Name, Width = 460, MaxHeight = 680, SizeToContent = SizeToContent.Height,
                WindowStyle = WindowStyle.None, AllowsTransparency = true, Background = Brushes.Transparent, ResizeMode = ResizeMode.NoResize,
                ShowInTaskbar = false, WindowStartupLocation = WindowStartupLocation.CenterOwner };
            window.Resources.MergedDictionaries.Add(new ResourceDictionary { Source = new Uri("pack://application:,,,/LaunchPad;component/Themes/ThemeCenter.xaml") });
            var panel = new StackPanel();
            var card = new Border { Padding = new Thickness(24), CornerRadius = new CornerRadius(20), BorderThickness = new Thickness(1), Child = new ScrollViewer { Content = panel, VerticalScrollBarVisibility = ScrollBarVisibility.Auto } };
            window.Content = card;
            WindowMaterialService.Attach(window, card, () => WindowMaterialService.ForWindow(this, _app.Config));
            InputBehavior.Apply(window);
            void Label(string text, int size = 12) { var label = new TextBlock { Text = text, FontSize = size, TextWrapping = TextWrapping.Wrap, Margin = new Thickness(0, 0, 0, 12) }; label.SetResourceReference(TextBlock.ForegroundProperty, "TextPrimaryBrush"); panel.Children.Add(label); }
            void Button(string text, Action action) { var b = new Button { Style = (Style)FindResource("PluginResultButtonStyle"), Content = text, Padding = new Thickness(12, 8, 12, 8), Margin = new Thickness(0, 4, 0, 4) }; b.Click += (_, _) => action(); panel.Children.Add(b); }
            Label(manifest.Name, 22); Label(manifest.Version + " · " + manifest.Author); Label(manifest.Description ?? "");
            if (manifest.SearchPrefix != null) Button(AppLanguage.T("搜索") + " · " + manifest.SearchPrefix, () => { window.Close(); SearchBox.Text = manifest.SearchPrefix + " "; SearchBox.Focus(); SearchBox.CaretIndex = SearchBox.Text.Length; });
            foreach (var command in manifest.Commands.Where(c => !c.Context))
            {
                var b = new Button { Style = (Style)FindResource("PluginResultButtonStyle"), Content = command.Title, Padding = new Thickness(12, 8, 12, 8), Margin = new Thickness(0, 4, 0, 4) };
                b.Click += async (_, _) => { b.IsEnabled = false; try { await ExecutePlugin(manifest.Id, command.Id, null, null); } finally { b.IsEnabled = true; } }; panel.Children.Add(b);
            }
            var inputs = new Dictionary<string, TextBox>();
            foreach (var setting in manifest.Settings)
            {
                Label(setting.Title); var input = new TextBox { Text = plugin.State.Settings.GetValueOrDefault(setting.Key, setting.Default), MaxLength = 4096, Padding = new Thickness(8), Margin = new Thickness(0, 0, 0, 8) }; inputs.Add(setting.Key, input); panel.Children.Add(input);
            }
            if (inputs.Count > 0) Button(AppLanguage.T("保存"), () => { try { foreach (var input in inputs) PluginService.Current.SetSetting(manifest.Id, input.Key, input.Value.Text); Label(AppLanguage.T("已保存")); } catch (Exception ex) { PromptDialog.Notify(window, AppLanguage.T("插件操作失败"), ex.Message); } });
            Button(AppLanguage.T("关闭"), () => window.Close());
            bool allowClose = false, closing = false;
            window.Closing += (_, e) => { if (allowClose) return; e.Cancel = true; if (closing) return; closing = true; MotionService.Hide(window, _app.Config, () => { allowClose = true; window.Close(); }); };
            window.Loaded += (_, _) => MotionService.EnterDialog(window, _app.Config);
            window.ShowDialog(); RefreshPluginDock(); return true;
        });
    }
}
