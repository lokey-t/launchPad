using System.Collections.Specialized;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using LaunchPad;
using LaunchPad.Controls;
using LaunchPad.Models;
using LaunchPad.Services;

class TestApp : App
{
    protected override void OnStartup(StartupEventArgs e) { }
    protected override void OnExit(ExitEventArgs e) { }
}
static class Program
{
    static void Check(bool ok, string name) { if (!ok) throw new Exception(name); Console.WriteLine("PASS " + name); }
    static void Pump(int ms = 80)
    {
        var frame = new DispatcherFrame();
        var timer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(ms) };
        timer.Tick += (_, _) => { timer.Stop(); frame.Continue = false; };
        timer.Start(); Dispatcher.PushFrame(frame);
    }
    static void Until(Func<bool> done) { for (int i=0;i<100&&!done();i++) Pump(50); Check(done(), "asynchronous operation completes"); }
    [STAThread] static void Main()
    {
        try { Run(); }
        catch (Exception ex) { Console.Error.WriteLine(ex); Environment.ExitCode = 1; }
    }
    static void Run()
    {
        Trace.Listeners.Add(new TextWriterTraceListener(Console.Out)); Trace.AutoFlush=true;
        const BindingFlags flags = BindingFlags.Instance | BindingFlags.NonPublic;
        var root = Path.Combine(Path.GetTempPath(), "LaunchPad-Performance-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(root);
        typeof(ConfigService).GetProperty("DataDirectory", BindingFlags.Static|BindingFlags.NonPublic)!.SetValue(null, root);
        var config = new LauncherConfig { AnimationMode="Off", HideOnFocusLost=false };
        var category = config.GetOrCreateCategory("Large");
        for (int i=0;i<5000;i++) category.Entries.Add(new AppItem { Name="Item " + i });
        var app = new TestApp { ShutdownMode=ShutdownMode.OnExplicitShutdown };
        SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
        typeof(App).GetProperty("Config")!.SetValue(app, config);
        foreach (var name in new[] { "Light", "Menus", "Scrollbars" }) app.Resources.MergedDictionaries.Add(new ResourceDictionary { Source=new Uri($"/LaunchPad;component/Themes/{name}.xaml", UriKind.Relative) });
        var clock = Stopwatch.StartNew();
        var window = new MainWindow(app) { Width=640, Height=480 };
        ((IDisposable)typeof(MainWindow).GetField("_gamepadNavigation", flags)!.GetValue(window)!).Dispose();
        window.Show(); Pump(); window.SelectCategory(category); Pump();
        var grid = (ItemsControl)window.FindName("IconGrid");
        var scroll = (ScrollViewer)window.FindName("GridScroll");
        var panel = VirtualizingWrapPanel.Find(grid);
        Check(panel.RealizedCount < 150 && panel.RealizedCount > 0, "5,000 tiles realize only viewport and overscan");
        Check(grid.ItemContainerGenerator.ContainerFromIndex(4999) == null, "offscreen final tile has no container");
        Console.WriteLine($"5,000 tiles: {panel.RealizedCount} containers; initial show and test pumps {clock.ElapsedMilliseconds} ms");
        scroll.ScrollToEnd(); Pump();
        Check(grid.ItemContainerGenerator.ContainerFromIndex(4999) != null && panel.RealizedCount < 150, "scroll to end realizes final row with bounded container count");
        panel.EnsureIndex(1000); Pump();
        typeof(MainWindow).GetMethod("FocusEntry", flags)!.Invoke(window, new object[] { grid, category.Entries[1000] });
        Pump();
        for (int i=0;i<20;i++) { GamepadNavigationService.Dispatch(window, Key.Down); Pump(5); }
        Check(Keyboard.FocusedElement is FrameworkElement { DataContext: AppItem focused } && category.Entries.IndexOf(focused) == 1000+20*panel.Columns, "keyboard navigation realizes rows beyond the viewport");
        panel.EnsureIndex(4999); Pump();
        Point bottom = panel.TranslatePoint(new Point(panel.ItemWidth/2, Math.Ceiling(5000d/panel.Columns)*panel.ItemHeight-1), (UIElement)window.FindName("Root"));
        int insertion = (int)typeof(MainWindow).GetMethod("InsertionAt", flags)!.Invoke(window, new object[] { grid, bottom });
        Check(insertion >= 4990 && insertion <= 5000, "drag insertion uses full grid coordinates while scrolled");
        category.Entries.Move(4999, 4995); Pump();
        category.Entries.RemoveAt(4998); Pump();
        Check(panel.RealizedCount > 0 && panel.RealizedCount < 150, "move and removal preserve virtualization and valid generator mapping");
        config.IconSize="Large"; window.ReloadFromConfig(); Pump();
        Check(Math.Abs(panel.ItemWidth-window.TileWidth)<.1 && panel.RealizedCount<150, "resizing tiles updates virtual layout");
        var collection = new RangeObservableCollection<int>(); int changes=0;
        collection.CollectionChanged += (_, e) => { Check(e.Action==NotifyCollectionChangedAction.Reset, "bulk update uses reset"); changes++; };
        collection.ReplaceAll(Enumerable.Range(0,5000).ToArray()); collection.ReplaceAll(Enumerable.Range(0,5000).ToArray());
        Check(changes==1, "unchanged collections emit no redundant rebuild");
        var first = ConfigService.QueueSave(config);
        category.Name="Latest";
        Check(ConfigService.Save(config), "synchronous save commits latest config");
        Until(()=>first.IsCompleted);
        Check(ConfigService.Deserialize(File.ReadAllText(ConfigService.ConfigPath)).Categories.Any(c=>c.Name=="Latest"), "older queued save cannot overwrite synchronous save");
        var png=Path.Combine(root,"icon.png");
        var encoder=new PngBitmapEncoder(); encoder.Frames.Add(BitmapFrame.Create(BitmapSource.Create(1,1,96,96,PixelFormats.Bgra32,null,new byte[]{0,0,255,255},4)));
        using(var output=File.Create(png))encoder.Save(output);
        var iconA=IconService.GetIconAsync(null,png); var iconB=IconService.GetIconAsync(null,png);
        Until(()=>iconA.IsCompleted&&iconB.IsCompleted);
        Check(iconA.Result?.IsFrozen==true && ReferenceEquals(iconA.Result,iconB.Result), "background icons are frozen and shared across duplicate requests");
        var entry=(AppItem)category.Entries[0]; panel=VirtualizingWrapPanel.Find(grid); panel.EnsureIndex(0); Pump(); entry.CustomIconPath=png;
        Check(grid.ItemContainerGenerator.ContainerFromIndex(0)!=null,"return to first item realizes its container after resize");
        var image=FindImage((DependencyObject)grid.ItemContainerGenerator.ContainerFromIndex(0));
        Until(()=>image?.Source!=null);
        Check(image.Source.IsFrozen, "visible binding updates asynchronously after custom icon change");
        var pluginRoot=Path.Combine(root,"CachePlugins");
        var packageRoot=Path.Combine(pluginRoot,"Packages","test.cache"); Directory.CreateDirectory(packageRoot);
        File.WriteAllText(Path.Combine(packageRoot,"plugin.json"),System.Text.Json.JsonSerializer.Serialize(new LaunchPad.Plugins.PluginManifest {Id="test.cache",Name="Cache fixture",Version="1.0",Executable="fixture.exe"}));
        var plugins=new LaunchPad.Plugins.PluginService(pluginRoot);
        var manifest=plugins.List().Single().Manifest;
        Check(ReferenceEquals(manifest,plugins.List().Single().Manifest),"unchanged plugin list reuses cached manifest without parsing it again");
        plugins.SetEnabled("test.cache",true);
        Check(plugins.List().Single().State.Enabled,"plugin mutations invalidate list cache immediately");
        window.Hide(); app.Shutdown();
    }
    static Image FindImage(DependencyObject root)
    {
        if(root is Image image)return image;
        if(root==null)return null;
        for(int i=0;i<VisualTreeHelper.GetChildrenCount(root);i++)if(FindImage(VisualTreeHelper.GetChild(root,i)) is {} found)return found;
        return null;
    }
}
