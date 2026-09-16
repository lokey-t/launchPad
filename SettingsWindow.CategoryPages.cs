using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using LaunchPad.Controls;
using LaunchPad.Models;
using LaunchPad.Plugins;
using LaunchPad.Services;
namespace LaunchPad;
public partial class SettingsWindow
{
    public void RefreshCategoryPageOption()
    {
        if(CategoryPageBtn==null)return;
        CategoryPageBtn.Visibility=PluginService.Current.List().Any(p=>p.Manifest.Pages.Count>0)?Visibility.Visible:Visibility.Collapsed;
        CategoryPageBtn.IsEnabled=CategoryList.SelectedItem is AppCategory;
    }
    private void CategoryPage_Click(object sender,RoutedEventArgs e)
    {
        if(CategoryList.SelectedItem is not AppCategory category)return;
        var window=new Window{Owner=this,Title=AppLanguage.T("页面内容"),Width=520,MaxHeight=SystemParameters.WorkArea.Height*.85,SizeToContent=SizeToContent.Height,WindowStartupLocation=WindowStartupLocation.CenterOwner,WindowStyle=WindowStyle.None,AllowsTransparency=true,Background=Brushes.Transparent,ShowInTaskbar=false,ResizeMode=ResizeMode.NoResize};
        window.Resources.MergedDictionaries.Add(new ResourceDictionary{Source=new Uri("pack://application:,,,/LaunchPad;component/Themes/CategoryPagePicker.xaml")});
        var panel=new StackPanel();var card=new Border{CornerRadius=new CornerRadius(20),Padding=new Thickness(26),BorderThickness=new Thickness(1),Child=panel};window.Content=card;
        WindowMaterialService.Attach(window,card,()=>ThemeService.Global(_app.Config));InputBehavior.Apply(window);
        bool closing=false,allowClose=false;
        void Finish(bool accepted){if(closing)return;closing=true;MotionService.Hide(window,_app.Config,()=>window.Dispatcher.BeginInvoke(new Action(()=>{allowClose=true;window.DialogResult=accepted;})));}
        window.Closing+=(_,args)=>{if(!allowClose){args.Cancel=true;Finish(false);}};
        window.KeyDown+=(_,args)=>{if(args.Key==System.Windows.Input.Key.Escape){args.Handled=true;Finish(false);}};
        TextBlock Text(string value,int size=12,bool secondary=true){var text=new TextBlock{Text=value,FontSize=size,TextWrapping=TextWrapping.Wrap};text.SetResourceReference(TextBlock.ForegroundProperty,secondary?"TextSecondaryBrush":"TextPrimaryBrush");return text;}
        Button Button(string label,Action action){var b=new Button{Content=label,Style=(Style)window.FindResource("PagePickerButton"),Padding=new Thickness(18,9,18,9),MinWidth=88,HorizontalContentAlignment=HorizontalAlignment.Center};b.Click+=(_,_)=>action();return b;}
        var heading=new DockPanel{Margin=new Thickness(0,0,0,8)};var close=Button("×",()=>Finish(false));close.MinWidth=0;close.Width=30;close.Height=30;close.Padding=new Thickness(0);close.BorderThickness=new Thickness(0);close.Background=Brushes.Transparent;close.ToolTip=AppLanguage.T("关闭");DockPanel.SetDock(close,Dock.Right);heading.Children.Add(close);var title=Text(AppLanguage.T("页面内容"),22,false);title.FontWeight=FontWeights.SemiBold;heading.Children.Add(title);panel.Children.Add(heading);
        var caption=Text(category.Name,13);caption.Margin=new Thickness(0,0,0,20);panel.Children.Add(caption);
        var choices=new StackPanel();panel.Children.Add(new ScrollViewer{Content=choices,MaxHeight=Math.Max(140,Math.Min(360,SystemParameters.WorkArea.Height*.85-275)),VerticalScrollBarVisibility=ScrollBarVisibility.Auto,HorizontalScrollBarVisibility=ScrollBarVisibility.Disabled});
        string choice=category.PluginPage;var buttons=new Dictionary<Button,(string Key,TextBlock Tick,TextBlock Title,TextBlock Description,PluginSvgIcon Icon)>();
        void Select(){foreach(var pair in buttons){bool selected=pair.Value.Key==choice;pair.Key.SetResourceReference(Control.BackgroundProperty,selected?"TabActiveBgBrush":"SubPanelBgBrush");pair.Key.SetResourceReference(Control.BorderBrushProperty,selected?"AccentBrush":"BorderBrush");pair.Value.Tick.Text=selected?"✓":"";pair.Value.Tick.SetResourceReference(TextBlock.ForegroundProperty,selected?"TabActiveTextBrush":"AccentBrush");pair.Value.Title.SetResourceReference(TextBlock.ForegroundProperty,selected?"TabActiveTextBrush":"TextPrimaryBrush");pair.Value.Description.SetResourceReference(TextBlock.ForegroundProperty,selected?"TabActiveTextBrush":"TextSecondaryBrush");pair.Value.Description.Opacity=selected?.8:1;pair.Value.Icon.SetResourceReference(PluginSvgIcon.ForegroundProperty,selected?"TabActiveTextBrush":"TextPrimaryBrush");}}
        void Option(string name,string description,string key,PluginManifest manifest=null,bool enabled=true)
        {
            var row=new Grid();row.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(36)});row.ColumnDefinitions.Add(new ColumnDefinition());row.ColumnDefinitions.Add(new ColumnDefinition{Width=new GridLength(24)});
            var icon=manifest==null?new PluginSvgIcon(PluginSvgGraphic.Parse("<svg viewBox='0 0 24 24' fill='none' stroke='currentColor' stroke-width='1.75'><rect x='3' y='3' width='7' height='7' rx='2'/><rect x='14' y='3' width='7' height='7' rx='2'/><rect x='3' y='14' width='7' height='7' rx='2'/><rect x='14' y='14' width='7' height='7' rx='2'/></svg>")):PluginSvgIcon.Create(PluginService.Current.GetIconPath(manifest),manifest.Id);icon.Width=icon.Height=22;icon.Opacity=.75;row.Children.Add(icon);
            var body=new StackPanel{Margin=new Thickness(8,0,8,0)};var nameText=Text(name,14,false);nameText.FontWeight=FontWeights.SemiBold;body.Children.Add(nameText);var descriptionText=Text(description);descriptionText.Margin=new Thickness(0,5,0,0);body.Children.Add(descriptionText);Grid.SetColumn(body,1);row.Children.Add(body);
            var tick=Text("",18,false);tick.VerticalAlignment=VerticalAlignment.Center;tick.HorizontalAlignment=HorizontalAlignment.Right;tick.SetResourceReference(TextBlock.ForegroundProperty,"AccentBrush");Grid.SetColumn(tick,2);row.Children.Add(tick);
            var button=Button("",()=>{choice=key;Select();});button.MinWidth=0;button.Padding=new Thickness(14);button.HorizontalContentAlignment=HorizontalAlignment.Stretch;button.Margin=new Thickness(0,0,0,10);button.Content=row;button.IsEnabled=enabled;buttons.Add(button,(key,tick,nameText,descriptionText,icon));choices.Children.Add(button);
        }
        Option(AppLanguage.T("默认文件列表"),AppLanguage.T("显示分类中的应用、文件和文件夹。"),null);
        foreach(var plugin in PluginService.Current.List().Where(p=>p.Manifest.Pages.Count>0))foreach(var page in plugin.Manifest.Pages)
            Option(page.Name,plugin.Manifest.Name+" · "+AppLanguage.T(plugin.State.Enabled?(plugin.Manifest.Permissions.Contains(CategoryPageFiles.ReadPermission)?"可读取本分类文件":"独立页面") : "已停用"),$"plugin:{plugin.Manifest.Id}:{page.Id}",plugin.Manifest,plugin.State.Enabled);
        var hint=Text(AppLanguage.T("切换页面不会移动或删除文件，可随时恢复文件列表。"));hint.Margin=new Thickness(0,8,0,18);panel.Children.Add(hint);
        if(choice!=null&&!PluginPages.List().Any(p=>p.Key==choice))hint.Text=AppLanguage.T("当前页面不可用，可恢复默认文件列表。");
        var footer=new StackPanel{Orientation=Orientation.Horizontal,HorizontalAlignment=HorizontalAlignment.Right};var cancel=Button(AppLanguage.T("取消"),()=>Finish(false));cancel.Margin=new Thickness(0,0,10,0);footer.Children.Add(cancel);
        var save=Button(AppLanguage.T("保存"),()=>{if(choice!=null&&!PluginPages.List().Any(p=>p.Key==choice)){hint.Text=AppLanguage.T("当前页面不可用，可恢复默认文件列表。");return;}Finish(true);});save.SetResourceReference(Control.BackgroundProperty,"AccentBrush");save.SetResourceReference(Control.ForegroundProperty,"TabActiveTextBrush");save.BorderThickness=new Thickness(0);footer.Children.Add(save);panel.Children.Add(footer);
        Select();window.Loaded+=(_,_)=>MotionService.EnterDialog(window,_app.Config);
        if(window.ShowDialog()!=true)return;
        if(category.PluginPage==choice)return;
        category.PluginPage=choice;_app.SaveConfig();_app.RefreshCategoryPage();
    }
}
