using System.IO;
using System.Reflection;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Threading;
using LaunchPad;
using LaunchPad.Models;
using LaunchPad.Services;
class TestApp:App { protected override void OnStartup(StartupEventArgs e){} protected override void OnExit(ExitEventArgs e){} }
static class Program {
 static void Pump(int ms) { var frame=new DispatcherFrame();var timer=new DispatcherTimer{Interval=TimeSpan.FromMilliseconds(ms)};timer.Tick+=(_,_)=>{timer.Stop();frame.Continue=false;};timer.Start();Dispatcher.PushFrame(frame); }
 static object Call(object o,string name,params object[] args)=>o.GetType().GetMethod(name,BindingFlags.Instance|BindingFlags.NonPublic)!.Invoke(o,args);
 static void Check(bool ok,string message) { if(!ok)throw new Exception(message);Console.WriteLine("PASS "+message); }
 [STAThread] static void Main(){try{Run();}catch(Exception e){Console.Error.WriteLine(e);Environment.ExitCode=1;}}
 static void Run(){
 var root=Path.Combine(Path.GetTempPath(),"LaunchPad-FolderMotion-"+Guid.NewGuid().ToString("N"));Directory.CreateDirectory(root);
 typeof(ConfigService).GetProperty("DataDirectory",BindingFlags.Static|BindingFlags.NonPublic)!.SetValue(null,root);
 var config=new LauncherConfig{AnimationMode="Smooth",HideOnFocusLost=false};
 var category=config.GetOrCreateCategory("Test");var folder=new AppFolder{Name="Folder",Items=new(){new AppItem{Name="A"},new AppItem{Name="B"},new AppItem{Name="C"}}};category.Entries.Add(folder);
 var app=new TestApp{ShutdownMode=ShutdownMode.OnExplicitShutdown};typeof(App).GetProperty("Config")!.SetValue(app,config);
 foreach(var name in new[]{"Light","Menus","Scrollbars"})app.Resources.MergedDictionaries.Add(new ResourceDictionary{Source=new Uri($"/LaunchPad;component/Themes/{name}.xaml",UriKind.Relative)});
 var window=new MainWindow(app);window.Show();Pump(150);window.SelectCategory(category);Pump(400);
 for(int pass=0;pass<2;pass++){
 Call(window,"OpenFolder",folder);Pump(650);
 Call(window,"CloseFolderWithAnim",new object[]{null});
 var moving=(System.Collections.IEnumerable)typeof(MainWindow).GetField("_movingIcons",BindingFlags.Instance|BindingFlags.NonPublic)!.GetValue(window)!;
 int count=0;
 foreach(var icon in moving){var type=icon.GetType();var glyph=(Border)type.GetField("Glyph")!.GetValue(icon)!;
 Check(glyph.RenderTransformOrigin==new Point() && !IconHoverMotion.GetEnabled(glyph),"morph owns top-left transform without hover interference");
 var small=(Rect)type.GetField("Small")!.GetValue(icon)!;var large=(Rect)type.GetField("Large")!.GetValue(icon)!;
 var scale=(ScaleTransform)type.GetField("Scale")!.GetValue(icon)!;var pos=(TranslateTransform)type.GetField("Position")!.GetValue(icon)!;
 scale.BeginAnimation(ScaleTransform.ScaleXProperty,null);scale.BeginAnimation(ScaleTransform.ScaleYProperty,null);pos.BeginAnimation(TranslateTransform.XProperty,null);pos.BeginAnimation(TranslateTransform.YProperty,null);
 scale.ScaleX=small.Width/large.Width;scale.ScaleY=small.Height/large.Height;pos.X=small.X;pos.Y=small.Y;
 window.UpdateLayout();
 var actual=glyph.TransformToAncestor((Visual)window.FindName("Root")).TransformBounds(new Rect(glyph.RenderSize));
 Check(Math.Abs(actual.X-small.X)<.1 && Math.Abs(actual.Y-small.Y)<.1 && Math.Abs(actual.Width-small.Width)<.1,$"closing glyph endpoint matches thumbnail bounds: actual={actual}, expected={small}, large={large}, size={glyph.RenderSize}");count++;}
 Check(count==3,"all folder glyphs participate");Pump(550);
 }
 window.Hide();app.Shutdown();
 }
}
