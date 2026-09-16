using System.IO;
using System.IO.Compression;
using System.Text.Json;
using LaunchPad.Plugins;
using LaunchPad.PluginSdk;
class Program
{
 static void Assert(bool value,string message){if(!value)throw new Exception(message);Console.WriteLine("PASS "+message);}
 static async Task Reject(Func<Task> action,string message){bool rejected=false;try{await action();}catch{rejected=true;}Assert(rejected,message);}
 [STAThread] static void Main(string[] args){try{Run(args).GetAwaiter().GetResult();}catch(Exception ex){Console.Error.WriteLine(ex);Environment.ExitCode=1;}}
 static async Task Run(string[] args)
 {
  var root=Path.Combine(Path.GetTempPath(),"LaunchPad-PluginTests-"+Guid.NewGuid().ToString("N"));Directory.CreateDirectory(root);
  var service=new PluginService(Path.Combine(root,"plugins"));
  var runningChanges=new System.Collections.Concurrent.ConcurrentQueue<int>();service.RunningChanged+=()=>runningChanges.Enqueue(service.RunningCount);
  foreach(var shape in new[]{"<path d='M3 3L21 21' stroke='#000000'/>","<rect x='3' y='3' width='18' height='18' fill='#000000'/>","<circle cx='12' cy='12' r='8' fill='#000000'/>"}){
   var graphic=LaunchPad.Controls.PluginSvgGraphic.Parse("<svg viewBox='0 0 24 24'>"+shape+"</svg>");Assert(graphic.Parts.Count>0,"passive SVG geometry renders with theme paint");
  }
  foreach(var unsafeSvg in new[]{"<svg viewBox='0 0 24 24'><script>alert(1)</script></svg>","<svg viewBox='0 0 24 24'><image href='https://example.com/a.png'/></svg>","<!DOCTYPE svg [<!ENTITY x SYSTEM 'file:///C:/test'>]><svg viewBox='0 0 24 24'>&x;</svg>","<svg viewBox='0 0 24 24'><path d='M0 0L1 1' fill='url(https://example.com)'/></svg>"})
   await Reject(()=>Task.Run(()=>LaunchPad.Controls.PluginSvgGraphic.Parse(unsafeSvg)),"active/external SVG content rejected");
  service.Install(Path.Combine(args[0],"Calculator.qdtplugin"));
  Assert(!service.List().Single().State.Enabled,"install never executes or enables plugin");
  await Reject(()=>service.Invoke("sample.calculator",new(){Method="execute",Command="copy"}),"disabled plugin cannot run");
  service.SetEnabled("sample.calculator",true);Assert(service.RunningCount==0,"enabled idle plugin is not running");
  var results=await service.Search("= 12 * 3",default);Assert(results.Single().Result.Title=="36","search invokes independent calculator process");
  var response=await service.Invoke("sample.calculator",new(){Method="execute",Command="copy",Value="36"});Assert(response.Action=="clipboard"&&response.Value=="36","explicit result action uses permission-checked host response");
  service.SetSetting("sample.calculator","digits","2");Assert((await service.Search("= 1 / 3",default)).Single().Result.Title=="0.33","host settings reach plugin");
  service.Install(Path.Combine(args[0],"PathTools.qdtplugin"));service.SetEnabled("sample.path-tools",true);
  response=await service.Invoke("sample.path-tools",new(){Method="execute",Command="copy-path",ContextPath=root});Assert(response.Value==root,"context command receives selected path");
  service.SetSetting("sample.path-tools","folder",root);File.WriteAllText(Path.Combine(root,"hello.txt"),"test");
  Assert((await service.Search("path hello",default)).Single().Result.Title=="hello.txt","folder search uses configured root");
  var fixture=Path.Combine(root,"fixture");Directory.CreateDirectory(fixture);
  foreach(var file in Directory.GetFiles(args[1]))File.Copy(file,Path.Combine(fixture,Path.GetFileName(file)));
  var manifest=new PluginManifest{Id="test.fixture",SupportsHotkey=true,HasWindow=true,Name="Fixture",Version="1.0",Executable="Fixture.exe",Commands=new(){new(){Id="run",Title="Run"}},Settings=new(){new(){Key="mode",Title="Mode",Default="invalid"}}};
  File.WriteAllText(Path.Combine(fixture,"plugin.json"),JsonSerializer.Serialize(manifest));var package=Path.Combine(root,"fixture.qdtplugin");ZipFile.CreateFromDirectory(fixture,package);
  service.Install(package);service.SetEnabled(manifest.Id,true);
  for(int i=0;i<3;i++)await Reject(()=>service.Invoke(manifest.Id,new(){Method="execute",Command="run"}),"malformed response rejected");
  Assert(!service.List().Single(p=>p.Manifest.Id==manifest.Id).State.Enabled,"three failures automatically disable plugin");
  Assert(service.List().Single(p=>p.Manifest.Id==manifest.Id).State.Errors.Count==3,"bounded error history persisted");
  service.SetEnabled(manifest.Id,true);service.SetSetting(manifest.Id,"mode","effect");
  await Reject(()=>service.Invoke(manifest.Id,new(){Method="execute",Command="run"}),"undeclared host action rejected");
  service.SetSetting(manifest.Id,"mode","oversize");await Reject(()=>service.Invoke(manifest.Id,new(){Method="execute",Command="run"}),"oversized stdout rejected");
  service.SetEnabled(manifest.Id,true);service.SetSetting(manifest.Id,"mode","slow");
  using(var cancel=new CancellationTokenSource(300)){await Reject(()=>service.Invoke(manifest.Id,new(){Method="execute",Command="run"},cancel.Token),"cancellation terminates worker");}
  Assert(service.List().Single(p=>p.Manifest.Id==manifest.Id).State.Failures==0,"user cancellation is not counted as plugin failure");
  var watch=System.Diagnostics.Stopwatch.StartNew();await Reject(()=>service.Invoke(manifest.Id,new(){Method="execute",Command="run"}),"hung worker times out");Assert(watch.Elapsed.TotalSeconds<12,"timeout is bounded");
  service.SetEnabled(manifest.Id,true);
  var windowTask=service.Invoke(manifest.Id,new(){Method="window"});
  await Task.Delay(8500);
  Assert(!windowTask.IsCompleted,"window worker remains alive beyond command timeout");
  Assert(service.RunningCount==1,"running count includes open plugin window");
  service.SetEnabled(manifest.Id,false);
  await Reject(()=>windowTask,"disabling plugin terminates its window worker");
  Assert(service.RunningCount==0&&runningChanges.Contains(1)&&runningChanges.Contains(0),"running count and notifications reset after workers exit");
  Assert(service.List().Single(p=>p.Manifest.Id==manifest.Id).State.Failures==0,"closing disabled window does not record a failure");
  service.SetEnabled(manifest.Id,true);service.SetHotkey(manifest.Id,7,135);
  string userFile=Path.Combine(root,"plugins","Data",manifest.Id,"keep.txt");File.WriteAllText(userFile,"preserved user data");
  string Upgrade(string version,bool broken=false){var copy=JsonSerializer.Deserialize<PluginManifest>(JsonSerializer.Serialize(manifest));copy.Version=version;if(broken)copy.Executable="missing.exe";File.WriteAllText(Path.Combine(fixture,"plugin.json"),JsonSerializer.Serialize(copy));var path=Path.Combine(root,"upgrade-"+Guid.NewGuid().ToString("N")+".qdtplugin");ZipFile.CreateFromDirectory(fixture,path);return path;}
  string badUpgrade=Upgrade("1.1",true);
  await Reject(()=>service.InstallAsync(badUpgrade),"broken upgrade rejected before replacing old plugin");
  Assert(service.List().Single(p=>p.Manifest.Id==manifest.Id).Manifest.Version=="1.0","broken upgrade retains old manifest");
  var oldWindow=service.Invoke(manifest.Id,new(){Method="window"});Assert(service.RunningCount==1,"old plugin is running before upgrade");
  await service.InstallAsync(Upgrade("1.1"));await Reject(()=>oldWindow,"upgrade stops the old plugin worker");
  var updated=service.List().Single(p=>p.Manifest.Id==manifest.Id);
  Assert(updated.Manifest.Version=="1.1"&&updated.State.Enabled&&updated.State.Settings["mode"]=="slow"&&updated.State.HotkeyModifiers==7&&updated.State.HotkeyKey==135&&File.ReadAllText(userFile)=="preserved user data","upgrade preserves enabled state, settings, hotkey and data");
  await Reject(()=>service.InstallAsync(package),"downgrade rejected");
  string statePath=Path.Combine(root,"plugins","Data",manifest.Id,"state.json");
  using(var locked=new FileStream(statePath,FileMode.Open,FileAccess.Read,FileShare.None))await Reject(()=>service.InstallAsync(Upgrade("1.2")),"failed state commit triggers rollback");
  Assert(service.List().Single(p=>p.Manifest.Id==manifest.Id).Manifest.Version=="1.1","rollback restores previous plugin version");
  service.SetEnabled(manifest.Id,false);await service.InstallAsync(Upgrade("1.2"));Assert(!service.List().Single(p=>p.Manifest.Id==manifest.Id).State.Enabled,"upgrading disabled plugin keeps it disabled");
  service.SetEnabled(manifest.Id,true);var removedWindow=service.Invoke(manifest.Id,new(){Method="window"});await service.UninstallAsync(manifest.Id);await Reject(()=>removedWindow,"uninstall stops active worker");Assert(!service.List().Any(p=>p.Manifest.Id==manifest.Id)&&File.ReadAllText(userFile)=="preserved user data","uninstall retains independent user data");
  var unsafeZip=Path.Combine(root,"unsafe.qdtplugin");using(var zip=ZipFile.Open(unsafeZip,ZipArchiveMode.Create)){using(var w=new StreamWriter(zip.CreateEntry("plugin.json").Open()))w.Write(JsonSerializer.Serialize(new PluginManifest{Id="test.unsafe",Name="Unsafe",Version="1.0",Executable="bad.exe"}));using(var w=new StreamWriter(zip.CreateEntry("../escaped.exe").Open()))w.Write("no");}
  await Reject(()=>Task.Run(()=>service.Install(unsafeZip)),"archive traversal rejected");Assert(!File.Exists(Path.Combine(root,"plugins","escaped.exe")),"archive cannot escape staging");
  service.Uninstall("sample.calculator");Assert(!service.List().Any(p=>p.Manifest.Id=="sample.calculator"),"uninstall removes plugin registration");
  Assert(File.Exists(Path.Combine(root,"plugins","Data","sample.calculator","state.json")),"uninstall retains independent settings");
  Console.WriteLine("ALL PLUGIN CHECKS PASSED: "+root);
 }
}
