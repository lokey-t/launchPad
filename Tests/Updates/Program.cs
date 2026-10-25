using System.Diagnostics;
using System.IO;
using System.IO.Compression;
using System.Net;
using System.Net.Http;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using LaunchPad.Services;

class Handler : HttpMessageHandler
{
    public Func<string, HttpResponseMessage> Respond;
    public List<string> Requests = new();
    protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request,CancellationToken token)
    {
        token.ThrowIfCancellationRequested(); string url = request.RequestUri.ToString(); Requests.Add(url); return Task.FromResult(Respond(url));
    }
}
class Program
{
    static void Assert(bool value,string label) { if (!value) throw new Exception(label); Console.WriteLine("PASS " + label); }
    static HttpResponseMessage Data(byte[] bytes) => new(HttpStatusCode.OK) { Content = new ByteArrayContent(bytes) };
    static HttpResponseMessage Json(object obj) => Data(JsonSerializer.SerializeToUtf8Bytes(obj));
    static HttpResponseMessage Fail() => new(HttpStatusCode.ServiceUnavailable);
    static byte[] Gzip(byte[] bytes) { using var memory = new MemoryStream(); using (var gzip = new GZipStream(memory,CompressionLevel.Optimal,true)) gzip.Write(bytes); return memory.ToArray(); }
    static string Hash(byte[] bytes) => Convert.ToHexString(SHA256.HashData(bytes)).ToLowerInvariant();
    static UpdateFile FileEntry(string path,byte[] bytes) => new() { Path=path,Size=bytes.Length,Sha256=Hash(bytes),Asset="lp-"+Hash(bytes)+".gz" };
    static readonly string Root = Path.Combine(Path.GetTempPath(),"LaunchPad-UpdateTests-"+Guid.NewGuid().ToString("N"));
    [STAThread] static void Main(string[] args)
    {
        try { if (args.Contains("--ui")) UpdateUiTests.Run(); else if(args.Contains("--network")) Network().GetAwaiter().GetResult(); else Run().GetAwaiter().GetResult(); }
        catch (Exception ex) { Console.Error.WriteLine(ex); Environment.ExitCode = 1; }
    }
    static async Task Run()
    {
        Directory.CreateDirectory(Root);
        Assert(UpdateService.ParseVersion("v0.95") == UpdateService.ParseVersion("0.95.0.0"),"normalized versions");
        Assert(UpdateService.ParseVersion("v0.96-beta") == null && UpdateService.ParseVersion("v2.0") > UpdateService.ParseVersion("v1.99"),"stable versions only, numeric order");
        string nextVersion = $"v{UpdateService.CurrentVersion.Major + 1}.0";
        string newestVersion = $"v{UpdateService.CurrentVersion.Major + 1}.1";
        var handler = new Handler { Respond = url=>Json(new object[] {
            new {tag_name=url.Contains("github")?nextVersion:newestVersion,body="Notes",draft=false,prerelease=false,assets=Array.Empty<object>()},
            new {tag_name="v9.0",draft=false,prerelease=true,assets=Array.Empty<object>()},
            new {tag_name="v10.0",draft=true,prerelease=false,assets=Array.Empty<object>()} }) };
        var service = new UpdateService(new HttpClient(handler));
        Assert((await service.CheckAsync()).Version == UpdateService.ParseVersion(newestVersion),"newest mirror wins, preview and drafts skipped");
        handler.Respond = url=>url.Contains("github") ? Fail() : Json(new[]{new {tag_name=nextVersion,assets=Array.Empty<object>()}});
        Assert((await service.CheckAsync()).Mirrors.Single().Source == "Gitee","one unavailable source falls back");
        handler.Respond = _=>Fail();
        bool rejected = false; try { await service.CheckAsync(); } catch (IOException) { rejected=true; } Assert(rejected,"offline is not reported as up to date");
        foreach (string path in new[]{"../outside.dll","C:/outside.dll","folder\\test.dll","CON.dll","folder/aux.json","config.json","ThemeAssets/test.dll","test.ps1","file.dll:evil","folder./file.dll"})
        {
            rejected=false; try { UpdateService.SafePath(Root,path); } catch (IOException) { rejected=true; } Assert(rejected,"reject "+path);
        }
        Assert(!UpdateService.ValidAssetUrl("https://evil.com/lokey-t/launchPad/releases/download/v1/a.dll") && !UpdateService.ValidAssetUrl("https://github.com/other/repo/releases/download/v1/a.dll"),"asset repository boundary");
        string install = Path.Combine(Root,"install"); Directory.CreateDirectory(install);
        byte[] exe = Encoding.UTF8.GetBytes("unchanged test executable"), dll = File.ReadAllBytes(typeof(UpdateService).Assembly.Location);
        File.WriteAllBytes(Path.Combine(install,"LaunchPad.exe"),exe);
        File.WriteAllText(Path.Combine(install,"LaunchPad.dll"),"old");
        var files = new List<UpdateFile> { FileEntry("LaunchPad.exe",exe),FileEntry("LaunchPad.dll",dll) };
        var manifest = new UpdateManifest { Version=UpdateService.CurrentVersion.ToString(),Runtime=UpdateService.Runtime,Flavor=UpdateService.Flavor,Files=files };
        var mirrors = new List<UpdateRelease>();
        foreach (var source in new[]{"GitHub","Gitee"})
        {
            string prefix = $"https://{source.ToLowerInvariant()}.com/lokey-t/launchPad/releases/download/v0.95/";
            mirrors.Add(new(source,"v0.95",UpdateService.CurrentVersion,"Notes",files.Select(f=>new ReleaseAsset(f.Asset,prefix+f.Asset,null)).Append(new(UpdateService.ManifestName,prefix+UpdateService.ManifestName,null)).ToList(),0));
        }
        var offer = new UpdateOffer(UpdateService.CurrentVersion,mirrors);
        handler.Requests.Clear();
        handler.Respond = url=>url.EndsWith(".json") ? Data(Encoding.UTF8.GetPreamble().Concat(JsonSerializer.SerializeToUtf8Bytes(manifest)).ToArray()) : url.Contains("github") ? Data(Gzip(Encoding.UTF8.GetBytes("corrupt"))) : Data(Gzip(dll));
        var prepared = await service.PrepareAsync(offer,install,false,null,CancellationToken.None);
        Assert(prepared.Files.Count==1 && prepared.Files[0].Path=="LaunchPad.dll","incremental downloads changed file only");
        Assert(handler.Requests.All(u=>!u.EndsWith(files[0].Asset)) && handler.Requests.Any(u=>u.Contains("gitee") && u.EndsWith(files[1].Asset)),"unchanged file skipped, corrupt mirror fails over");
        Assert(File.ReadAllText(Path.Combine(install,"LaunchPad.dll"))=="old","staging never edits current installation");
        UpdateService.DeleteStage(prepared.Directory); Assert(!Directory.Exists(prepared.Directory),"staging cleanup");
        using var cancellation = new CancellationTokenSource(); cancellation.Cancel();
        rejected=false; try { await service.PrepareAsync(offer,install,false,null,cancellation.Token); } catch(OperationCanceledException) { rejected=true; } Assert(rejected,"cancel download");
        manifest.Files.Add(files[0]); rejected=false; try { UpdateService.ValidateManifest(manifest,offer,install); } catch(IOException) { rejected=true; } Assert(rejected,"reject duplicate install paths"); manifest.Files.RemoveAt(2);
        manifest.Runtime="win-other"; rejected=false; try { UpdateService.ValidateManifest(manifest,offer,install); } catch(IOException) { rejected=true; } Assert(rejected,"reject wrong architecture"); manifest.Runtime=UpdateService.Runtime;
        byte[] archive;
        using (var memory=new MemoryStream())
        {
            using(var zip=new ZipArchive(memory,ZipArchiveMode.Create,true)) foreach(var f in files) { using var s=zip.CreateEntry("LaunchPad/"+f.Path).Open(); s.Write(f.Path.EndsWith(".dll")?dll:exe); }
            archive=memory.ToArray();
        }
        string name=$"LaunchPad-v{UpdateService.DisplayVersion(offer.Version)}-{UpdateService.Runtime}"+(UpdateService.Flavor=="framework-dependent"?"-framework-dependent":"")+".zip";
        var fullOffer=new UpdateOffer(offer.Version,new(){new("GitHub","v0.95",offer.Version,"",new(){new(name,"https://github.com/lokey-t/launchPad/releases/download/v0.95/"+name,"sha256:"+Hash(archive))},0)});
        handler.Respond=_=>Data(archive);
        prepared=await service.PrepareAsync(fullOffer,install,true,null,CancellationToken.None);
        Assert(prepared.Files.Count==1 && UpdateService.Hash(Path.Combine(prepared.Directory,"LaunchPad.dll")).Equals(Hash(dll),StringComparison.OrdinalIgnoreCase),"legacy full ZIP verified and staged, unchanged files skipped"); UpdateService.DeleteStage(prepared.Directory);
        var checksumOffer=new UpdateOffer(offer.Version,new(){new("Gitee","vtest",offer.Version,"",new(){
            new("setup.exe.sha256.txt","https://gitee.com/lokey-t/launchPad/releases/download/vtest/setup.exe.sha256.txt",null),
            new($"LaunchPad-v{UpdateService.DisplayVersion(offer.Version)}-sha256.txt","https://gitee.com/lokey-t/launchPad/releases/download/vtest/checksums",null),
            new(name,"https://gitee.com/lokey-t/launchPad/releases/download/vtest/"+name,null)},0)});
        handler.Respond=url=>url.EndsWith("checksums") ? Data(Encoding.UTF8.GetBytes(Hash(archive)+"  "+name)) : url.EndsWith(".zip") ? Data(archive) : Fail();
        prepared=await service.PrepareAsync(checksumOffer,install,false,null,CancellationToken.None);
        Assert(prepared.Files.Count==1,"no manifest uses full fallback and release-wide checksum instead of installer checksum");
        UpdateService.DeleteStage(prepared.Directory);
        await Bundles(service,handler,install,files,exe,dll,fullOffer,archive);
        await OrganizedLayout(service,handler,exe,dll);
        await Installer(false); await Installer(true);
        Console.WriteLine("ALL UPDATE CHECKS PASSED. Isolated files: "+Root);
    }
    static async Task OrganizedLayout(UpdateService service, Handler handler, byte[] exe, byte[] dll)
    {
        string root=Path.Combine(Root,"organized"); Directory.CreateDirectory(root);
        byte[] baseline=File.ReadAllBytes(typeof(UpdateBaselineFixture).Assembly.Location);
        File.WriteAllBytes(Path.Combine(root,"LaunchPad.exe"),exe);
        File.WriteAllBytes(Path.Combine(root,"LaunchPad.dll"),baseline);
        byte[] Zip(bool full) { using var memory=new MemoryStream(); using(var zip=new ZipArchive(memory,ZipArchiveMode.Create,true)) {
            if(full) { using var output=zip.CreateEntry("LaunchPad.exe").Open(); output.Write(exe); }
            using var assembly=zip.CreateEntry("runtime/LaunchPad.dll").Open(); assembly.Write(dll);
        } return memory.ToArray(); }
        var archive=Zip(true); var delta=Zip(false);
        var files=new List<UpdateFile>{FileEntry("LaunchPad.exe",exe),FileEntry("runtime/LaunchPad.dll",dll)};
        var manifest=new UpdateManifest {Format=2,Version=UpdateService.CurrentVersion.ToString(),BaseVersion="0.1.0.0",Runtime=UpdateService.Runtime,Flavor=UpdateService.Flavor,Files=files,
            Bundle=new(){Asset="LaunchPad-delta-layout.zip",Size=delta.Length,Sha256=Hash(delta),Paths=new(){"runtime/LaunchPad.dll"}}};
        string prefix="https://github.com/lokey-t/launchPad/releases/download/vtest/";
        string name=$"LaunchPad-v{UpdateService.DisplayVersion(UpdateService.CurrentVersion)}-{UpdateService.Runtime}"+(UpdateService.Flavor=="framework-dependent"?"-framework-dependent":"")+".zip";
        var offer=new UpdateOffer(UpdateService.CurrentVersion,new(){new("GitHub","vtest",UpdateService.CurrentVersion,"",new(){
            new(UpdateService.BundleManifestName,prefix+UpdateService.BundleManifestName,null), new(manifest.Bundle.Asset,prefix+manifest.Bundle.Asset,null),new(name,prefix+name,"sha256:"+Hash(archive))},0)});
        handler.Respond=url=>url.EndsWith(".json")?Json(manifest):Data(url.EndsWith(manifest.Bundle.Asset)?delta:archive);
        foreach(bool nested in new[]{false,true}) {
            if(nested) { Directory.CreateDirectory(Path.Combine(root,"runtime")); File.WriteAllBytes(Path.Combine(root,"runtime/LaunchPad.dll"),baseline); File.WriteAllText(Path.Combine(root,"LaunchPad.dll"),"stale old assembly"); }
            handler.Requests.Clear();
            var prepared=await service.PrepareAsync(offer,root,false,null,CancellationToken.None);
            Assert(prepared.Files.Single().Path=="runtime/LaunchPad.dll" && handler.Requests.Any(u=>u.EndsWith(manifest.Bundle.Asset)),nested?"organized baseline delta ignores old root assembly":"flat baseline migrates to organized layout via delta");
            UpdateService.DeleteStage(prepared.Directory);
        }
        var full=await service.PrepareAsync(offer,root,true,null,CancellationToken.None);
        Assert(UpdateService.Hash(Path.Combine(full.Directory,"runtime/LaunchPad.dll")).Equals(Hash(dll),StringComparison.OrdinalIgnoreCase),"organized full ZIP verifies nested assembly version");
        UpdateService.DeleteStage(full.Directory);
    }
    static async Task Bundles(UpdateService service, Handler handler, string install, List<UpdateFile> files, byte[] exe, byte[] dll, UpdateOffer fullOffer, byte[] fullZip)
    {
        byte[] baseline = File.ReadAllBytes(typeof(UpdateBaselineFixture).Assembly.Location);
        File.WriteAllBytes(Path.Combine(install,"LaunchPad.dll"),baseline);
        byte[] MakeZip(string path, byte[] content) { using var memory = new MemoryStream(); using (var zip = new ZipArchive(memory,ZipArchiveMode.Create,true)) { using var output = zip.CreateEntry(path).Open(); output.Write(content); } return memory.ToArray(); }
        byte[] delta = MakeZip("LaunchPad.dll",dll);
        var manifest = new UpdateManifest { Format=2,Version=fullOffer.Version.ToString(),BaseVersion="0.1.0.0",Runtime=UpdateService.Runtime,Flavor=UpdateService.Flavor,Files=files,
            Bundle=new() { Asset="LaunchPad-delta-test.zip",Size=delta.Length,Sha256=Hash(delta),Paths=new(){"LaunchPad.dll"} } };
        var mirrors = new List<UpdateRelease>();
        foreach (string source in new[]{"GitHub","Gitee"})
        {
            string prefix=$"https://{source.ToLowerInvariant()}.com/lokey-t/launchPad/releases/download/vtest/";
            mirrors.Add(new(source,"vtest",fullOffer.Version,"",new() { new(UpdateService.BundleManifestName,prefix+UpdateService.BundleManifestName,null),new(manifest.Bundle.Asset,prefix+manifest.Bundle.Asset,null),fullOffer.Mirrors[0].Assets[0] },0));
        }
        var offer = new UpdateOffer(fullOffer.Version,mirrors);
        handler.Respond=url => url.EndsWith(".json") ? Json(manifest) : url.EndsWith(manifest.Bundle.Asset) ? (url.Contains("github") ? Data(new byte[]{1}) : Data(delta)) : Data(fullZip);
        handler.Requests.Clear();
        var prepared=await service.PrepareAsync(offer,install,false,null,CancellationToken.None);
        Assert(prepared.Files.Count==1 && UpdateService.Hash(Path.Combine(prepared.Directory,"LaunchPad.dll")).Equals(Hash(dll),StringComparison.OrdinalIgnoreCase),"bundle stages changed file only");
        Assert(handler.Requests.Any(u=>u.Contains("gitee") && u.EndsWith("delta-test.zip")) && !handler.Requests.Any(u=>u.EndsWith(fullOffer.Mirrors[0].Assets[0].Name)),"corrupt bundle fails over to second mirror without full download");
        Assert(UpdateService.Hash(Path.Combine(install,"LaunchPad.dll")).Equals(Hash(baseline),StringComparison.OrdinalIgnoreCase),"bundle leaves installation untouched before handoff");
        UpdateService.DeleteStage(prepared.Directory);
        File.WriteAllText(Path.Combine(install,"LaunchPad.exe"),"damaged omitted file");
        handler.Requests.Clear();
        prepared=await service.PrepareAsync(offer,install,false,null,CancellationToken.None);
        Assert(prepared.Files.Count==2 && !handler.Requests.Any(u=>u.EndsWith("delta-test.zip")),"mismatched omitted file uses full ZIP before downloading delta");
        UpdateService.DeleteStage(prepared.Directory);
        File.WriteAllBytes(Path.Combine(install,"LaunchPad.exe"),exe);
        manifest.BaseVersion="0.2.0.0";
        handler.Requests.Clear();
        prepared=await service.PrepareAsync(offer,install,false,null,CancellationToken.None);
        Assert(handler.Requests.Any(u=>u.EndsWith(fullOffer.Mirrors[0].Assets[0].Name)) && !handler.Requests.Any(u=>u.EndsWith("delta-test.zip")),"unsupported baseline uses full ZIP");
        UpdateService.DeleteStage(prepared.Directory);
        manifest.BaseVersion="0.1.0.0";
        delta=MakeZip("../outside.dll",dll); manifest.Bundle.Size=delta.Length; manifest.Bundle.Sha256=Hash(delta);
        handler.Requests.Clear();
        prepared=await service.PrepareAsync(offer,install,false,null,CancellationToken.None);
        Assert(handler.Requests.Any(u=>u.EndsWith(fullOffer.Mirrors[0].Assets[0].Name)) && !File.Exists(Path.Combine(Path.GetDirectoryName(prepared.Directory),"outside.dll")),"unsafe ZIP entry rejected with full fallback");
        UpdateService.DeleteStage(prepared.Directory);
        delta=MakeZip("LaunchPad.dll",Encoding.UTF8.GetBytes("wrong file")); manifest.Bundle.Size=delta.Length; manifest.Bundle.Sha256=Hash(delta);
        handler.Requests.Clear();
        prepared=await service.PrepareAsync(offer,install,false,null,CancellationToken.None);
        Assert(handler.Requests.Any(u=>u.EndsWith(fullOffer.Mirrors[0].Assets[0].Name)),"valid archive hash cannot bypass per-file verification");
        UpdateService.DeleteStage(prepared.Directory);
        using var cancelled=new CancellationTokenSource(); cancelled.Cancel();
        bool rejected=false; try { await service.PrepareAsync(offer,install,false,null,cancelled.Token); } catch(OperationCanceledException) { rejected=true; }
        Assert(rejected,"bundle cancellation does not fall back");
    }
    static async Task Network()
    {
        var service=new UpdateService(); var offer=await service.CheckAsync();
        Assert(offer!=null,"live release check");
        Console.WriteLine("Release "+offer.Version+" mirrors "+string.Join(", ",offer.Mirrors.Select(m=>m.Source)));
        Directory.CreateDirectory(Root);
        try
        {
            var prepared=await service.PrepareAsync(offer,Root,!UpdateService.SupportsIncremental(offer),null,CancellationToken.None);
            Assert(prepared.Files.Any(f=>f.Path=="LaunchPad.exe"),"live release download, checksum and version match");
            UpdateService.DeleteStage(prepared.Directory);
        }
        catch(IOException ex) when(ex.Message=="UpdateVersionMismatch" && offer.Version==UpdateService.ParseVersion("0.96"))
        {
            Console.WriteLine("PASS existing v0.96 contains v0.95 executable: mismatched release correctly rejected before installation.");
        }
        Console.WriteLine("LIVE CHECK PASSED; no installed application modified.");
    }
    static async Task Installer(bool locked)
    {
        string stage=Path.Combine(Root,locked?"rollback-stage":"success-stage"), target=Path.Combine(Root,locked?"rollback-install":"success-install");
        Directory.CreateDirectory(stage); Directory.CreateDirectory(target);
        var files=new List<UpdateFile>();
        foreach(string path in new[]{"first.dll","new.dll","locked.dll"})
        {
            byte[] bytes=Encoding.UTF8.GetBytes("new "+path); File.WriteAllBytes(Path.Combine(stage,path),bytes); files.Add(FileEntry(path,bytes));
            if(path!="new.dll") File.WriteAllText(Path.Combine(target,path),"old "+path);
        }
        string script=Path.Combine(stage,"install.ps1");
        using(var source=typeof(UpdateService).Assembly.GetManifestResourceStream("LaunchPad.UpdateInstaller.ps1")) using(var destination=File.Create(script)) source.CopyTo(destination);
        string result=Path.Combine(stage,"result.json"), job=Path.Combine(stage,"job.json");
        File.WriteAllText(job,JsonSerializer.Serialize(new {Root=target,Stage=stage,Files=files,Pid=int.MaxValue,Result=result,Restart=false}));
        using var block=locked?new FileStream(Path.Combine(target,"locked.dll"),FileMode.Open,FileAccess.Read,FileShare.Read):null;
        var info=new ProcessStartInfo {FileName=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.System),@"WindowsPowerShell\v1.0\powershell.exe"),UseShellExecute=false,CreateNoWindow=true,WindowStyle=ProcessWindowStyle.Hidden,RedirectStandardError=true};
        foreach(var a in new[]{"-NoProfile","-NonInteractive","-ExecutionPolicy","Bypass","-File",script,"-JobPath",job}) info.ArgumentList.Add(a);
        using var process=Process.Start(info);
        for(int i=0;i<100 && !File.Exists(Path.Combine(stage,"ready")) && !process.HasExited;i++) await Task.Delay(50);
        Assert(File.ReadAllText(Path.Combine(target,"first.dll"))=="old first.dll","helper waits for explicit handoff before replacement");
        File.WriteAllText(Path.Combine(stage,"go"),"go");
        await process.WaitForExitAsync(); var stderr=await process.StandardError.ReadToEndAsync();
        Assert(File.Exists(result),"installer writes result "+stderr);
        using var report=JsonDocument.Parse(File.ReadAllText(result).TrimStart('\uFEFF'));
        Assert(report.RootElement.GetProperty("Success").GetBoolean()!=locked,locked?"replacement error reported":"installer completed");
        if(locked) Assert(report.RootElement.GetProperty("RollbackOk").GetBoolean(),"successful rollback allows restarting the previous version");
        Assert(File.ReadAllText(Path.Combine(target,"first.dll"))==(locked?"old first.dll":"new first.dll"),locked?"previously replaced file rolled back":"replacement installed");
        Assert(File.Exists(Path.Combine(target,"new.dll"))!=locked,locked?"newly created file removed on rollback":"new file installed");
    }
}
