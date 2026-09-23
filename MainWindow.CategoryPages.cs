using System.Windows;
using System.Windows.Controls;
using System.Windows.Media.Animation;
using System.Windows.Threading;
using LaunchPad.Controls;
using LaunchPad.Models;
using LaunchPad.Services;
namespace LaunchPad;
public partial class MainWindow
{
    private PluginCategoryPage _categoryPage;
    private string _categoryPageKey;
    private int _pageGeneration;
    private readonly Grid _pageLayers=new();
    private readonly Dictionary<string,CachedCategoryPage> _pageCache=new();
    private PageLoadingPlaceholder _pageLoading;
    private DispatcherTimer _pageCleanup;
    private sealed class CachedCategoryPage
    {
        public string Key;
        public AppCategory Category;
        public PluginCategoryPage Page;
        public DateTime Used=DateTime.UtcNow;
        public CancellationTokenSource Lifetime=new();
    }
    private void InitializeCategoryPages()
    {
        PluginPageHost.Content=_pageLayers;
        IsVisibleChanged+=(_,_)=>RefreshCategoryPage();
        Plugins.PluginService.Current.Changed+=CategoryPagePluginsChanged;
        _pageCleanup=new DispatcherTimer{Interval=TimeSpan.FromMinutes(1)};
        _pageCleanup.Tick+=(_,_)=>{foreach(var entry in _pageCache.Values.Where(e=>e.Page!=_categoryPage&&DateTime.UtcNow-e.Used>TimeSpan.FromMinutes(10)).ToArray())RemoveCachedPage(entry);};_pageCleanup.Start();
        Loaded+=async(_,_)=>{await Task.Delay(800);if(!_app.IsQuitting)await PageWebEnvironments.WarmAsync(PluginPages.List().Where(p=>_app.Config.Categories.Any(c=>c.PluginPage==p.Key)).Select(p=>p.Plugin.Manifest.Id));};
        Closed+=(_,_)=>{Plugins.PluginService.Current.Changed-=CategoryPagePluginsChanged;_pageCleanup.Stop();DropAllCategoryPages();};
    }
    private void CategoryPagePluginsChanged(){if(!Dispatcher.HasShutdownStarted)Dispatcher.BeginInvoke(new Action(()=>{DropAllCategoryPages();RefreshCategoryPage();}));}
    private void StopPageLoading()
    {
        if(_pageLoading==null)return;_pageLayers.Children.Remove(_pageLoading);_pageLoading=null;
    }
    private void RemoveCachedPage(CachedCategoryPage entry)
    {
        if(!_pageCache.TryGetValue(entry.Key,out var current)||current!=entry)return;
        _pageCache.Remove(entry.Key);entry.Lifetime.Cancel();entry.Lifetime.Dispose();entry.Page.Dispose();_pageLayers.Children.Remove(entry.Page);
        if(_categoryPage==entry.Page){_categoryPage=null;_categoryPageKey=null;}
    }
    public void ReleasePluginPagesForRestore() => DropAllCategoryPages();
    private void DropAllCategoryPages(){ClearCategoryPage();foreach(var entry in _pageCache.Values.ToArray())RemoveCachedPage(entry);}
    private async void ParkPage(CachedCategoryPage entry)
    {
        if(!entry.Page.IsReady){RemoveCachedPage(entry);return;}
        bool paused=await entry.Page.PausePageAsync();
        if(!paused&&entry.Page!=_categoryPage)RemoveCachedPage(entry);
    }
    private void ClearCategoryPage()
    {
        ++_pageGeneration;StopPageLoading();var previous=_categoryPage;_categoryPage=null;_categoryPageKey=null;
        if(previous!=null){var entry=_pageCache.Values.FirstOrDefault(e=>e.Page==previous);if(entry!=null){entry.Used=DateTime.UtcNow;ParkPage(entry);}}
        PluginPageHost.Visibility=Visibility.Collapsed;GridScroll.Visibility=Visibility.Visible;
        PageNotice.Children.Clear();PageNotice.Visibility=Visibility.Collapsed;
    }
    private void PageMessage(string message,bool recovery)
    {
        PageNotice.Children.Clear();PageNotice.Visibility=Visibility.Visible;
        var text=new TextBlock{Text=message,TextWrapping=TextWrapping.Wrap,Margin=new Thickness(0,4,0,6)};text.SetResourceReference(TextBlock.ForegroundProperty,"TextSecondaryBrush");PageNotice.Children.Add(text);
        if(!recovery)return;
        var actions=new StackPanel{Orientation=Orientation.Horizontal};PageNotice.Children.Add(actions);
        void Button(string label,Action action){var button=new Button{Content=AppLanguage.T(label),Padding=new Thickness(10,5,10,5),Margin=new Thickness(0,0,8,6)};button.Click+=(_,_)=>action();actions.Children.Add(button);}
        if(message.Contains("WebView2"))Button("获取网页运行组件",()=>System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("https://developer.microsoft.com/microsoft-edge/webview2/"){UseShellExecute=true}));
        Button("重试页面",()=>RefreshCategoryPage(true));Button("恢复文件列表",()=>{if(_activeTab?.Category is {} category){category.PluginPage=null;_app.SaveConfig();}ClearCategoryPage();PruneCategoryPages();});
    }
    private void PruneCategoryPages()
    {
        var available=PluginPages.List().Select(p=>p.Key).ToHashSet();
        foreach(var entry in _pageCache.Values.Where(e=>!_app.Config.Categories.Contains(e.Category)||e.Key!=e.Category.Id+"|"+e.Category.PluginPage||!available.Contains(e.Category.PluginPage)).ToArray())RemoveCachedPage(entry);
    }
    private void PageFailed(CachedCategoryPage entry,string message)
    {
        bool active=entry.Page==_categoryPage;RemoveCachedPage(entry);
        if(active){ClearCategoryPage();_categoryPageKey=entry.Key;PageMessage(message,true);}
    }
    private void RevealCategoryPage(CachedCategoryPage entry)
    {
        if(entry.Page!=_categoryPage)return;
        entry.Page.BeginAnimation(OpacityProperty,null);entry.Page.Opacity=1;
        if(_pageLoading is not {} loading)return;
        double duration=MotionService.Duration(_app.Config,180);
        if(duration<=0){StopPageLoading();return;}
        entry.Page.BeginAnimation(OpacityProperty,new DoubleAnimation(0,1,TimeSpan.FromMilliseconds(duration)) { EasingFunction=LaunchPad.Services.MotionService.Easing((System.Windows.Application.Current as LaunchPad.App)?.Config) });
        var fade=new DoubleAnimation(1,0,TimeSpan.FromMilliseconds(duration)) { EasingFunction=LaunchPad.Services.MotionService.Easing((System.Windows.Application.Current as LaunchPad.App)?.Config) };fade.Completed+=(_,_)=>{if(_pageLoading==loading)StopPageLoading();};loading.BeginAnimation(OpacityProperty,fade);
    }
    public async void RefreshCategoryPage(bool force=false)
    {
        if(PluginPageHost==null||BackupService.Suspended)return;
        PruneCategoryPages();var category=_activeTab?.Category;
        if(!IsVisible||category?.PluginPage==null||!string.IsNullOrWhiteSpace(SearchBox.Text)){ClearCategoryPage();return;}
        string key=category.Id+"|"+category.PluginPage;
        if(!force&&key==_categoryPageKey){_categoryPage?.SendContext();return;}
        ClearCategoryPage();_categoryPageKey=key;int generation=_pageGeneration;
        if(_dragging||_externalDragging){_categoryPageKey=null;await Task.Delay(250);if(generation==_pageGeneration)RefreshCategoryPage();return;}
        if(force&&_pageCache.TryGetValue(key,out var old))RemoveCachedPage(old);
        _categoryPageKey=key;
        var selected=PluginPages.List().FirstOrDefault(p=>p.Key==category.PluginPage);
        if(selected==null){PageMessage(AppLanguage.T("插件页面不可用，已显示原有文件。"),true);return;}
        PluginPageHost.Visibility=Visibility.Visible;GridScroll.Visibility=Visibility.Collapsed;
        if(_pageCache.TryGetValue(key,out var cached))
        {
            cached.Used=DateTime.UtcNow;_categoryPage=cached.Page;cached.Page.ActivatePage();RevealCategoryPage(cached);return;
        }
        while(_pageCache.Count>=3)RemoveCachedPage(_pageCache.Values.OrderBy(e=>e.Used).First());
        var page=new PluginCategoryPage(selected,category,()=>ThemeService.Resolve(_app.Config,category),()=>_app.Config);
        var entry=new CachedCategoryPage{Key=key,Category=category,Page=page};_pageCache[key]=entry;_categoryPage=page;_pageLayers.Children.Add(page);page.Opacity=0;
        var loading=new PageLoadingPlaceholder(selected.Page.Name,_app.Config);_pageLoading=loading;_pageLayers.Children.Add(loading);
        loading.Cancel+=()=>{if(_categoryPage!=page)return;PageFailed(entry,AppLanguage.T("已暂时显示文件列表。"));};
        page.Failed+=message=>PageFailed(entry,message);page.Ready+=()=>RevealCategoryPage(entry);
        var timeoutToken=entry.Lifetime.Token;_=page.StartAsync();
        try{await Task.Delay(20000,timeoutToken);if(!page.IsReady)PageFailed(entry,AppLanguage.T("页面加载超时，已恢复文件列表。"));}catch(OperationCanceledException){}
    }
}
