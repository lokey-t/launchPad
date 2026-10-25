using System.IO;
using System.Reflection;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using System.Windows.Input;
using LaunchPad;
using LaunchPad.Models;
using LaunchPad.Services;
class TestApp:App { protected override void OnStartup(StartupEventArgs e){} protected override void OnExit(ExitEventArgs e){} }
static class Program {
 static void Pump(int ms){var f=new DispatcherFrame();var t=new DispatcherTimer{Interval=TimeSpan.FromMilliseconds(ms)};t.Tick+=(_,_)=>{t.Stop();f.Continue=false;};t.Start();Dispatcher.PushFrame(f);}
 static void Check(bool ok,string message){if(!ok)throw new Exception(message);Console.WriteLine("PASS "+message);}
 [STAThread] static void Main(){try{Run();}catch(Exception e){Console.Error.WriteLine(e);Environment.ExitCode=1;}}
 static void Run(){
 var root=Path.Combine(Path.GetTempPath(),"LaunchPad-SearchUi-"+Guid.NewGuid().ToString("N"));var disk=Path.Combine(root,"disk");Directory.CreateDirectory(disk);
 File.WriteAllText(Path.Combine(disk,"项目报告.pdf"),"test");File.WriteAllText(Path.Combine(disk,"项目图标.svg"),"test");
 typeof(ConfigService).GetProperty("DataDirectory",BindingFlags.Static|BindingFlags.NonPublic)!.SetValue(null,root);
 var config=new LauncherConfig{AnimationMode="Off",HideOnFocusLost=false};var category=config.GetOrCreateCategory("Work");var other=config.GetOrCreateCategory("Other");other.Entries.Add(new AppFolder{Name="Group",Items=new(){new AppItem{Name="项目应用",Path=Path.Combine(disk,"项目报告.pdf")}}});
 var app=new TestApp{ShutdownMode=ShutdownMode.OnExplicitShutdown};SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());typeof(App).GetProperty("Config")!.SetValue(app,config);
 foreach(var name in new[]{"Light","Menus","Scrollbars"})app.Resources.MergedDictionaries.Add(new ResourceDictionary{Source=new Uri($"/LaunchPad;component/Themes/{name}.xaml",UriKind.Relative)});
 using var index=new FileSearchIndex(Path.Combine(root,"cache"),()=>new[]{disk});
 var window=new MainWindow(app);typeof(MainWindow).GetField("_computerIndex",BindingFlags.Instance|BindingFlags.NonPublic)!.SetValue(window,index);
 window.Show();Pump(150);window.SelectCategory(category);Pump(100);
 var search=(TextBox)window.FindName("SearchBox");var added=(ItemsControl)window.FindName("AddedSearchResults");var files=(ItemsControl)window.FindName("ComputerSearchResults");var panel=(Border)window.FindName("FileSearchPanel");var section=(StackPanel)window.FindName("AddedSearchSection");
 search.Text="项目";for(int i=0;i<40&&files.Items.Count!=2;i++)Pump(100);
 Check(panel.IsVisible&&added.Items.Count==1&&files.Items.Count==2,"results combine apps across categories and folders with computer files");
 Check(added.Items[0] is AppItem && added.ItemTemplate==window.FindResource("AddedSearchIconTemplate"),"added apps use themed icon cards");
 void Key(FrameworkElement target,Key key){target.RaiseEvent(new KeyEventArgs(Keyboard.PrimaryDevice,PresentationSource.FromVisual(window),Environment.TickCount,key){RoutedEvent=Keyboard.PreviewKeyDownEvent});}
 search.Focus();Key(search,System.Windows.Input.Key.Enter);
 Check(Keyboard.FocusedElement is Button appButton && appButton.DataContext is AppItem,"Enter selects added application without launching");
 Key((FrameworkElement)Keyboard.FocusedElement,System.Windows.Input.Key.Down);
 Check(Keyboard.FocusedElement is Button fileButton && fileButton.DataContext is SearchResultRow,"Down navigates from app icons to computer files");
 Key((FrameworkElement)Keyboard.FocusedElement,System.Windows.Input.Key.Up);
 Check(Keyboard.FocusedElement is Button backButton && backButton.DataContext is AppItem,"Up navigates back to application icons");
 Key((FrameworkElement)Keyboard.FocusedElement,System.Windows.Input.Key.Right);
 Check(Keyboard.FocusedElement is Button rightButton && rightButton.DataContext is SearchResultRow,"Right navigates to next result");
 search.Focus();
 search.Focus();search.CaretIndex=0;GamepadNavigationService.Dispatch(window,System.Windows.Input.Key.Right);
 Check(Keyboard.FocusedElement==window.FindName("ThemeButton"),"controller leaves populated search for theme while results are open");
 GamepadNavigationService.Dispatch(window,System.Windows.Input.Key.Right);
 Check(Keyboard.FocusedElement==window.FindName("SettingsBtn"),"controller reaches settings while results are open");
 search.Focus();search.CaretIndex=0;
 Key(search,System.Windows.Input.Key.Right);
 Check(Keyboard.FocusedElement==search,"keyboard keeps caret editing within populated search");
 Check(((SearchResultRow)files.Items[0]).Details.Contains("202"),"file row includes date and metadata");
 for(int i=0;i<100&&files.Items.Cast<SearchResultRow>().Any(r=>r.Icon==null);i++)Pump(100);
 Check(files.Items.Cast<SearchResultRow>().All(r=>r.Icon!=null&&r.Icon.IsFrozen),"computer results load frozen Windows Shell icons asynchronously");
 window.Width=640;window.UpdateLayout();Pump(100);Check(panel.ActualWidth>400,"results panel fits minimum window width");
 Directory.CreateDirectory("obj/search-shots");var bitmap=new RenderTargetBitmap((int)window.ActualWidth,(int)window.ActualHeight,96,96,PixelFormats.Pbgra32);bitmap.Render(window);var encoder=new PngBitmapEncoder();encoder.Frames.Add(BitmapFrame.Create(bitmap));using(var output=File.Create("obj/search-shots/results.png"))encoder.Save(output);
 search.Text="不存在";Pump(400);Check(section.Visibility==Visibility.Collapsed&&files.Items.Count==0,"unmatched app section is hidden and empty file state appears");
 search.Text="项用";Pump(400);Check(added.Items.Count==1,"fuzzy query finds application in real search UI");
 search.Text="项目";search.Text="图标";Pump(500);Check(files.Items.Count==1&&((SearchResultRow)files.Items[0]).Name=="项目图标.svg","stale search cannot replace newest results");
 search.Clear();Check(panel.Visibility==Visibility.Collapsed,"clearing search restores homepage");
 var activate=typeof(MainWindow).GetMethod("TryActivateSearchResult",BindingFlags.Instance|BindingFlags.NonPublic)!;
 bool Activate(string path)=>(bool)activate.Invoke(window,new object[]{path})!;
 var report=Path.Combine(disk,"项目报告.pdf");
 Check(Activate(report)&&!Activate(report.ToUpperInvariant()),"double-click activation is accepted only once for the same file");
 Check(Activate(Path.Combine(disk,"项目图标.svg")),"different search result can be opened immediately");
 Check(!Activate(Path.Combine(disk,"项目图标.svg")),"repeated activation is suppressed after the first action completes");
 Pump(System.Windows.Forms.SystemInformation.DoubleClickTime+50);
 Check(Activate(Path.Combine(disk,"项目图标.svg")),"result can be opened again after the double-click interval");
 search.Text="项目";Pump(400);window.Close();Pump(100);
 Check(!window.IsVisible&&search.Text==""&&added.Items.Count==0&&files.Items.Count==0&&panel.Visibility==Visibility.Collapsed,"closing window clears query and search results");
 window.Show();Pump(400);
 Check(search.Text==""&&panel.Visibility==Visibility.Collapsed&&files.Items.Count==0,"reopening window stays on homepage without stale search results");
 search.Text="图标";window.Hide();window.Show();Pump(400);
 Check(search.Text==""&&files.Items.Count==0&&panel.Visibility==Visibility.Collapsed,"hiding during pending search prevents stale results after reopening");
 window.Hide();index.Dispose();app.Shutdown();
 }
}
