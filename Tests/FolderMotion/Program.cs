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
 foreach(int total in new[]{3,40,61}){
 folder.Items.Clear();for(int i=0;i<total;i++)folder.Items.Add(new AppItem{Name="Item "+i});folder.RefreshThumb();window.UpdateLayout();
 for(int pass=0;pass<2;pass++){
 Call(window,"OpenFolder",folder);Pump(700);
 var scroll=(ScrollViewer)window.FindName("FolderScroll");
 if(total>4){scroll.ScrollToBottom();window.UpdateLayout();Pump(80);Check(scroll.VerticalOffset>0,"large folder is scrolled");}
 // Drive the real morph clock to its final frame without the close callback hiding it.
 Call(window,"PrepareMovingIcons",false);
 Call(window,"AnimateMovingIcons",false,1d,null);Pump(80);window.UpdateLayout();
 var moving=(System.Collections.IEnumerable)typeof(MainWindow).GetField("_movingIcons",BindingFlags.Instance|BindingFlags.NonPublic)!.GetValue(window)!;
 int count=0;
 foreach(var icon in moving){var type=icon.GetType();var glyph=(Border)type.GetField("Glyph")!.GetValue(icon)!;
 Check(glyph.RenderTransformOrigin==new Point() && !IconHoverMotion.GetEnabled(glyph),"morph owns transform");
 var small=(Rect)type.GetField("Small")!.GetValue(icon)!;
 var actual=glyph.TransformToAncestor((Visual)window.FindName("Root")).TransformBounds(new Rect(glyph.RenderSize));
 Check(Math.Abs(actual.X-small.X)<.1 && Math.Abs(actual.Y-small.Y)<.1 && Math.Abs(actual.Width-small.Width)<.1 && Math.Abs(actual.Height-small.Height)<.1,"closing glyph endpoint matches thumbnail bounds");
 Check(glyph.Padding.Equals(type.GetField("SmallPadding")!.GetValue(icon)) && glyph.CornerRadius.Equals(type.GetField("SmallRadius")!.GetValue(icon)),"closing surface padding and radius match thumbnail");
 if(count>=4){var clip=((Canvas)window.FindName("FolderMorphLayer")).Clip.Bounds;Check(!clip.IntersectsWith(actual),"extra entries are outside the final preview clip");}
 count++;}
 Check(count==total,"all folder glyphs participate");
 var details=(System.Collections.IEnumerable)typeof(MainWindow).GetField("_thumbnailDetails",BindingFlags.Instance|BindingFlags.NonPublic)!.GetValue(window)!;
 int detailCount=0;foreach(FrameworkElement detail in details){Check(detail.Opacity==1,"thumbnail detail visible before handoff");detailCount++;}
 Check(detailCount==(total>4?2:1),"caption and count badge preserved");
 Call(window,"HideFolderNow");window.UpdateLayout();
 Check(((Canvas)window.FindName("FolderMorphLayer")).Children.Count==0,"temporary visuals restored");
 // Also exercise the normal completion callback and an interrupted opening.
 Call(window,"OpenFolder",folder);Pump(pass==0?700:50);Call(window,"CloseFolderWithAnim",new object[]{null});Pump(600);
 Check(((FrameworkElement)window.FindName("FolderOverlay")).Visibility==Visibility.Collapsed,"normal and interrupted close complete");
 }
 }
 window.Hide();app.Shutdown();
 }
}
