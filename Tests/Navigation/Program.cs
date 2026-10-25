using System.IO;
using System.Reflection;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Threading;
using LaunchPad;
using LaunchPad.Models;
using LaunchPad.Services;
class TestApp:App { protected override void OnStartup(StartupEventArgs e){} protected override void OnExit(ExitEventArgs e){} }
static class Program
{
 static void Check(bool ok,string message){if(!ok)throw new Exception(message);Console.WriteLine("PASS "+message);}
 static void Pump(int ms=100){var f=new DispatcherFrame();var t=new DispatcherTimer{Interval=TimeSpan.FromMilliseconds(ms)};t.Tick+=(_,_)=>{t.Stop();f.Continue=false;};t.Start();Dispatcher.PushFrame(f);}
 [STAThread] static void Main(){try{Run();}catch(Exception e){Console.Error.WriteLine(e);Environment.ExitCode=1;}}
 static void Run()
 {
  var tracker=new GamepadKeyTracker();
  Check(tracker.Read(0,5000,0,0)==Key.None,"stick dead zone ignores drift");
  Check(tracker.Read(8,0,0,10)==Key.Right && tracker.Read(8,0,0,100)==Key.None && tracker.Read(8,0,0,400)==Key.Right,"directions repeat after initial delay");
  Check(tracker.Read(0x1000,0,0,500)==Key.Enter && tracker.Read(0x1000,0,0,2000)==Key.None,"holding confirm never repeats");
  tracker.Read(0x1000,0,0,2100,true);Check(tracker.Read(0x1000,0,0,3000)==Key.None,"held input on activation is suppressed");
  tracker.Read(0,0,0,3100);Check(tracker.Read(0x1000,0,0,3200)==Key.Enter,"released and pressed confirm works");
  Check(GamepadKeyTracker.Decode(0,short.MinValue,0)==Key.Left && GamepadKeyTracker.Decode(0x200,0,0)==Key.PageDown,"stick extrema and shoulder mapping");
  tracker.Read(0,0,0,4000);
  Check(tracker.Read(8,0,0,4010)==Key.Right && tracker.Read(8,0,0,4259)==Key.None && tracker.Read(8,0,0,4260)==Key.Right && tracker.Read(8,0,0,4335)==Key.Right,"direction repeat uses 250 ms then 75 ms");
  Check(GamepadKeyTracker.Decode(0,11000,0)==Key.Right,"moderate stick movement responds without pushing halfway");
  int samples=0;
  using(var poller=new GamepadPoller(slot=> { if(slot!=0){Thread.Sleep(800);return new GamepadReading(false);}Interlocked.Increment(ref samples);return new GamepadReading(true,8); }))
  {
   poller.Foreground=true;
   var watch=System.Diagnostics.Stopwatch.StartNew();
   while(Volatile.Read(ref samples)<4 && watch.ElapsedMilliseconds<350)Thread.Sleep(5);
   Check(Volatile.Read(ref samples)>=4 && poller.Latest(0).Buttons==8,"slow disconnected slots do not block connected controller sampling");
   poller.Dispose();Check(poller.Completion.Wait(2000),"sampler workers stop cleanly");
  }
  var root=Path.Combine(Path.GetTempPath(),"LaunchPad-Navigation-"+Guid.NewGuid().ToString("N"));Directory.CreateDirectory(root);
  typeof(ConfigService).GetProperty("DataDirectory",BindingFlags.Static|BindingFlags.NonPublic)!.SetValue(null,root);
  var config=new LauncherConfig{AnimationMode="Off",HideOnFocusLost=false};var cat=config.GetOrCreateCategory("Work");var other=config.GetOrCreateCategory("Other");
  var folder=new AppFolder{Name="Folder",Items=new(){new AppItem{Name="One",Path="C:/missing-one.exe"},new AppItem{Name="Two",Path="C:/missing-two.exe"}}};
  cat.Entries.Add(folder);cat.Entries.Add(new AppItem{Name="Three",Path="C:/missing-three.exe"});other.Entries.Add(new AppItem{Name="Other",Path="C:/missing-other.exe"});
  var app=new TestApp{ShutdownMode=ShutdownMode.OnExplicitShutdown};SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());typeof(App).GetProperty("Config")!.SetValue(app,config);
  foreach(var name in new[]{"Light","Menus","Scrollbars"})app.Resources.MergedDictionaries.Add(new ResourceDictionary{Source=new Uri($"/LaunchPad;component/Themes/{name}.xaml",UriKind.Relative)});
  var window=new MainWindow(app);((IDisposable)typeof(MainWindow).GetField("_gamepadNavigation",BindingFlags.Instance|BindingFlags.NonPublic)!.GetValue(window)!).Dispose();
  window.Show();Pump();window.SelectCategory(cat);Pump();
  void Press(Key key){GamepadNavigationService.Dispatch(window,key);Pump();}
  var search=(TextBox)window.FindName("SearchBox");search.Focus();
  var theme=(Button)window.FindName("ThemeButton");var settings=(Button)window.FindName("SettingsBtn");
  Press(System.Windows.Input.Key.Right);Check(Keyboard.FocusedElement==theme,"search right selects theme button");
  Press(System.Windows.Input.Key.Right);Check(Keyboard.FocusedElement==settings,"theme right selects settings button");
  Press(System.Windows.Input.Key.Left);Press(System.Windows.Input.Key.Left);Check(Keyboard.FocusedElement==search,"header left returns to search");
  var surface=(FrameworkElement)window.FindName("SearchContainer");
  var adorners=System.Windows.Documents.AdornerLayer.GetAdornerLayer(surface).GetAdorners(surface);
  Check(NavigationBehavior.GetFocusTarget(search)==surface && adorners?.Any(a=>a.AdornedElement==surface)==true,"focus ring encloses whole search surface including magnifier");
  theme.Visibility=Visibility.Collapsed;Press(System.Windows.Input.Key.Right);Check(Keyboard.FocusedElement==settings,"hidden theme button is skipped");
  theme.Visibility=Visibility.Visible;search.Focus();Press(System.Windows.Input.Key.Down);
  Check(Keyboard.FocusedElement is Border {DataContext:AppFolder},"Down from empty search selects first launcher tile");
  Press(System.Windows.Input.Key.Enter);Check(Keyboard.FocusedElement is Border {DataContext:AppItem item} && item.Name=="One","confirm opens folder and focuses its first item");
  Press(System.Windows.Input.Key.Right);Check(Keyboard.FocusedElement is Border {DataContext:AppItem next} && next.Name=="Two","direction moves within folder");
  Press(System.Windows.Input.Key.Escape);Check(Keyboard.FocusedElement is Border {DataContext:AppFolder},"back closes folder and restores original focus");
  config.AnimationMode="Balanced";
  Press(System.Windows.Input.Key.Enter);Pump(600);Check(Keyboard.FocusedElement is Border {DataContext:AppItem},"animated folder opening transfers focus after transition");
  Press(System.Windows.Input.Key.Escape);Pump(600);Check(Keyboard.FocusedElement is Border {DataContext:AppFolder},"animated folder closing restores focus after transition");
  config.AnimationMode="Off";
  Press(System.Windows.Input.Key.PageDown);Check(Keyboard.FocusedElement is Border {DataContext:AppItem otherItem} && otherItem.Name=="Other","shoulder/page key switches category and focuses content");
  Directory.CreateDirectory("obj/navigation-shots");
  var bitmap=new System.Windows.Media.Imaging.RenderTargetBitmap((int)window.ActualWidth,(int)window.ActualHeight,96,96,System.Windows.Media.PixelFormats.Pbgra32);bitmap.Render(window);
  var encoder=new System.Windows.Media.Imaging.PngBitmapEncoder();encoder.Frames.Add(System.Windows.Media.Imaging.BitmapFrame.Create(bitmap));using(var output=File.Create("obj/navigation-shots/focus.png"))encoder.Save(output);
  var selectedEntry=(FrameworkElement)Keyboard.FocusedElement;
  Press(System.Windows.Input.Key.Apps);Pump();Check(selectedEntry.ContextMenu?.IsOpen==true,"menu key opens selected entry actions");
  if(selectedEntry.ContextMenu!=null)selectedEntry.ContextMenu.IsOpen=false;
  window.Hide();
  var panel=new StackPanel();var button=new Button{Content="Action"};var toggle=new CheckBox{Content="Toggle"};int clicks=0;button.Click+=(_,_)=>clicks++;panel.Children.Add(button);panel.Children.Add(toggle);
  var dialog=new Window{Content=panel,Width=300,Height=200};InputBehavior.Apply(dialog);dialog.Show();Pump();button.Focus();GamepadNavigationService.Dispatch(dialog,System.Windows.Input.Key.Enter);Pump();Check(clicks==1,"confirm invokes standard dialog button once");
  GamepadNavigationService.Dispatch(dialog,System.Windows.Input.Key.Down);GamepadNavigationService.Dispatch(dialog,System.Windows.Input.Key.Enter);Pump();Check(toggle.IsChecked==true,"directions and confirm operate a settings toggle");dialog.Close();app.Shutdown();
 }
}
