using System.IO;
using System.Reflection;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Threading;
using LaunchPad;using LaunchPad.Models;using LaunchPad.Services;
class TestApp:App {protected override void OnStartup(StartupEventArgs e){}protected override void OnExit(ExitEventArgs e){}}
static class Program {
static void Check(bool ok,string msg){if(!ok)throw new Exception(msg);Console.WriteLine("PASS "+msg);}
static void Pump(int ms=100){var f=new DispatcherFrame();var t=new DispatcherTimer{Interval=TimeSpan.FromMilliseconds(ms)};t.Tick+=(_,_)=>{t.Stop();f.Continue=false;};t.Start();Dispatcher.PushFrame(f);}
[STAThread]static void Main(){try{Run();}catch(Exception e){Console.Error.WriteLine(e);Environment.ExitCode=1;}}
static void Run(){
var root=Path.Combine(Path.GetTempPath(),"LaunchPad-DragPreview-"+Guid.NewGuid().ToString("N"));Directory.CreateDirectory(root);typeof(ConfigService).GetProperty("DataDirectory",BindingFlags.Static|BindingFlags.NonPublic)!.SetValue(null,root);
var config=new LauncherConfig{AnimationMode="Off",HideOnFocusLost=false};var cat=config.GetOrCreateCategory("Many");var other=config.GetOrCreateCategory("Target");other.Entries.Add(new AppItem{Name="Target item",Path="C:/test-target.exe"});
for(int i=0;i<61;i++)cat.Entries.Add(new AppItem{Name="Item "+i,Path="C:/test-"+i+".exe"});
var app=new TestApp{ShutdownMode=ShutdownMode.OnExplicitShutdown};SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());typeof(App).GetProperty("Config")!.SetValue(app,config);
foreach(var name in new[]{"Light","Menus","Scrollbars"})app.Resources.MergedDictionaries.Add(new ResourceDictionary{Source=new Uri($"/LaunchPad;component/Themes/{name}.xaml",UriKind.Relative)});
var w=new MainWindow(app){Width=640,Height=480};const BindingFlags flags=BindingFlags.Instance|BindingFlags.NonPublic;
void Set(string name,object value)=>typeof(MainWindow).GetField(name,flags)!.SetValue(w,value);
object Get(string name)=>typeof(MainWindow).GetField(name,flags)!.GetValue(w);
void Call(string name,params object[] values)=>typeof(MainWindow).GetMethod(name,flags)!.Invoke(w,values);
((IDisposable)Get("_gamepadNavigation")).Dispose();w.Show();Pump();w.SelectCategory(cat);Pump();
var grid=(ItemsControl)w.FindName("IconGrid");var scroll=(ScrollViewer)w.FindName("GridScroll");
Point Pos(AppEntry entry)=>((FrameworkElement)grid.ItemContainerGenerator.ContainerFromItem(entry)).TranslatePoint(new Point(),scroll);
int cols=cat.Entries.TakeWhile(e=>Math.Abs(Pos(e).Y-Pos(cat.Entries[0]).Y)<1).Count();
while(cat.Entries.Count>cols*7+1)cat.Entries.RemoveAt(cat.Entries.Count-1);
while(cat.Entries.Count<cols*7+1)cat.Entries.Add(new AppItem{Name="Extra",Path="C:/extra.exe"});
grid.UpdateLayout();scroll.ScrollToBottom();Pump();Check(scroll.VerticalOffset>0,"large category is scrolled to final single-item row");
var dragged=cat.Entries.Last();var neighbor=cat.Entries[cat.Entries.Count-2];int count=cat.Entries.Count;
Set("_dragEntry",dragged);Set("_dragging",true);config.AnimationMode="Balanced";
var before=Pos(neighbor);Call("RemoveGridDragPlaceholder");w.UpdateLayout();var immediate=Pos(neighbor);
Check((before-immediate).Length<2,"removing last-row placeholder preserves on-screen position despite scroll clamping");
Check(cat.Entries.Count==count && !grid.Items.Contains(dragged),"preview removal does not change source data");
Pump(50);before=Pos(neighbor);Call("PreviewGridPlacement",0);w.UpdateLayout();immediate=Pos(neighbor);
Check((before-immediate).Length<2,"returning placeholder mid-animation continues from its current position");
Pump(240);before=Pos(neighbor);Call("ResetDragPreview");w.UpdateLayout();immediate=Pos(neighbor);
Check((before-immediate).Length<2,"resetting a preview animates instead of snapping");
Pump(240);Call("RemoveGridDragPlaceholder");w.SelectCategory(other);Pump(300);Check(Get("_dragPreview")==null,"category switch discards previous category preview");
Call("PreviewGridPlacement",1);Check(grid.Items.Count==2 && grid.Items.Contains(other.Entries[0]) && grid.Items.Contains(dragged),"target category preview uses target items only");
Check(cat.Entries.Count==count && other.Entries.Count==1,"hovering across categories leaves ownership unchanged");
Set("_dragging",false);Call("ResetDragPreview");w.Hide();app.Shutdown();
}}
