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
 var file=Path.Combine(root,"中文 & file.qdtplugin");File.WriteAllText(file,"test");
 var directory=Path.Combine(root,"folder.with.dots.lnk");Directory.CreateDirectory(directory);
 Check(ExplorerIntegration.GetImportPath(new[]{ExplorerIntegration.AddArgument,file})==file,"explicit Explorer command accepts Unicode path");
 Check(ExplorerIntegration.GetImportPath(new[]{file})==null,"normal association remains separate");
 Check(ExplorerIntegration.GetImportPath(new[]{ExplorerIntegration.AddArgument,"relative.txt"})==null,"relative command rejected");
 category.Entries.Clear();window.AddExplorerFile(file);window.AddExplorerFile(directory);window.AddExplorerFile(file);
 Check(category.Entries.Count==2,"file and directory added; duplicate not added");
 Check(((AppItem)category.Entries[1]).Name=="folder.with.dots.lnk","directory name preserved without shortcut parsing");
 Check(File.Exists(file) && Directory.Exists(directory),"original files stay in place");
 typeof(BackupFileAssociation).GetProperty("PipeName",BindingFlags.Static|BindingFlags.NonPublic)!.SetValue(null,"LaunchPad.Test."+Guid.NewGuid().ToString("N"));
 using(var cancellation=new CancellationTokenSource()){
 var received=new System.Threading.Tasks.TaskCompletionSource<string>();
 var listener=Task.Run(()=>BackupFileAssociation.Listen(_=>received.TrySetException(new Exception("Incorrect association route")),cancellation.Token,addFile:path=>received.TrySetResult(path)));
 Check(BackupFileAssociation.ForwardAdd(file),"secondary process sends import request");
 Check(received.Task.Wait(5000) && received.Task.Result==file,"plugin extension uses add route, not plugin installer");
 cancellation.Cancel();try{listener.GetAwaiter().GetResult();}catch(OperationCanceledException){}
 }
 window.Hide();app.Shutdown();
 }
}
