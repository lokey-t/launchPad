using System.Diagnostics;
using System.IO;
using System.IO.Compression;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;
using LaunchPad.PluginSdk;
namespace LaunchPad.Plugins;

public sealed class PluginCommand { public string Id { get; set; } public string Title { get; set; } public bool Context { get; set; } }
public sealed class PluginSetting { public string Key { get; set; } public string Title { get; set; } public string Default { get; set; } = ""; }
public sealed class PluginIconStyle { public string Id {get;set;} public string Name {get;set;} public string Renderer {get;set;} public IconEffectDefinition Effect {get;set;} }
public sealed class PluginPage { public string Id {get;set;} public string Name {get;set;} public string Entry {get;set;} }
public sealed class PluginManifest
{
    public string Id { get; set; }
    public string Name { get; set; }
    public string Version { get; set; }
    public string Description { get; set; }
    public string Author { get; set; }
    public int ApiVersion { get; set; } = 1;
    public string Executable { get; set; }
    public string Runtime { get; set; } = "Native";
    public int DotNetMajor { get; set; } = 8;
    public string Icon { get; set; }
    public bool HasWindow { get; set; }
    public bool SupportsHotkey { get; set; }
    public List<PluginPage> Pages {get;set;} = new();
    public List<PluginIconStyle> IconStyles { get; set; } = new();
    public string SearchPrefix { get; set; }
    public List<string> Permissions { get; set; } = new();
    public List<PluginCommand> Commands { get; set; } = new();
    public List<PluginSetting> Settings { get; set; } = new();
}
public sealed class PluginState
{
    [System.Text.Json.Serialization.JsonExtensionData]
    public Dictionary<string, JsonElement> Extra { get; set; }
    public int HotkeyModifiers { get; set; }
    public int HotkeyKey { get; set; }
    public bool Enabled { get; set; }
    public int Failures { get; set; }
    public string LastError { get; set; }
    public List<string> Errors { get; set; } = new();
    public Dictionary<string,string> Settings { get; set; } = new();
}
public sealed record InstalledPlugin(PluginManifest Manifest, PluginState State);
public sealed record PluginSearchResult(string PluginId, string PluginName, Result Result);

/// <summary>Native plugins are trusted programs, not sandboxed code. Only host-mediated effects are permission gated.</summary>
public sealed class PluginService
{
    private static readonly Lazy<PluginService> Shared = new(()=>new(Path.Combine(Services.ConfigService.DataDirectory,"Plugins")));
    public static PluginService Current => Shared.Value;
    public static void StopIfStarted() { if(Shared.IsValueCreated)Shared.Value.Stop(); }
    private readonly CancellationTokenSource _shutdown = new();
    public void Stop() { _shutdown.Cancel(); }
    private readonly string _root;
    private readonly object _gate = new();
    private readonly SemaphoreSlim _slots = new(4);
    private readonly Dictionary<string,SemaphoreSlim> _locks = new();
    private readonly Dictionary<string,CancellationTokenSource> _running = new();
    private readonly HashSet<string> _activeProcesses = new();
    public int RunningCount { get { lock(_gate)return _activeProcesses.Count; } }
    public event Action RunningChanged;
    public event Action Changed;
    private readonly HashSet<string> _changing=new();
    private bool _maintenance;
    private void EnsureAvailable() { if (_maintenance) throw new IOException("Plugin backup/restore is in progress."); }
    public async Task BeginMaintenanceAsync()
    {
        lock (_gate)
        {
            EnsureAvailable();
            if (_changing.Count != 0) throw new IOException("A plugin installation is in progress.");
            _maintenance = true;
            foreach (var running in _running.Values) running.Cancel();
        }
        var deadline = DateTime.UtcNow.AddSeconds(12);
        while (true)
        {
            lock (_gate) { if (_running.Count == 0 && _activeProcesses.Count == 0) return; }
            if (DateTime.UtcNow >= deadline) { EndMaintenance(); throw new IOException("Plugin has not stopped. Please retry."); }
            await Task.Delay(50);
        }
    }
    public void EndMaintenance() { lock (_gate) _maintenance = false; NotifyChanged(); }
    private SemaphoreSlim Serial(string id){lock(_gate){if(!_locks.TryGetValue(id,out var serial))_locks[id]=serial=new(1);return serial;}}
    public void SetHotkey(string id,int modifiers,int key)
    {
        if((modifiers==0)!=(key==0)||modifiers<0||modifiers>15||key<0||key>254)throw new IOException("Invalid plugin hotkey");
        lock(_gate){EnsureAvailable();if(!Manifest(id).SupportsHotkey)throw new IOException("Plugin does not support hotkeys");var state=State(id);state.HotkeyModifiers=modifiers;state.HotkeyKey=key;Save(id,state);}
        NotifyChanged();
    }
    private static readonly JsonSerializerOptions Json = new() { PropertyNameCaseInsensitive=true, WriteIndented=false };
    public PluginService(string root) { _root=Path.GetFullPath(root); }
    private string Packages => Path.Combine(_root,"Packages");
    private string Data => Path.Combine(_root,"Data");
    private static void CheckId(string id) { if(!Regex.IsMatch(id??"",@"^[a-z][a-z0-9.-]{2,79}$") || id.Contains(".."))throw new IOException("Invalid plugin ID"); }
    private static string SafePath(string root,string relative)
    {
        if(string.IsNullOrWhiteSpace(relative) || relative.Length>220 || relative.Contains('\\') || relative.Split('/').Any(s=>!Regex.IsMatch(s,@"^[a-zA-Z0-9_][a-zA-Z0-9_.-]*$") || s.EndsWith('.') || Regex.IsMatch(s,@"^(CON|PRN|AUX|NUL|COM[0-9]|LPT[0-9])(\.|$)",RegexOptions.IgnoreCase)))throw new IOException("Invalid plugin path");
        string full=Path.GetFullPath(Path.Combine(root,relative));
        for(string current=full;current!=null;current=Path.GetDirectoryName(current))
            if((File.Exists(current)||Directory.Exists(current)) && (File.GetAttributes(current)&FileAttributes.ReparsePoint)!=0)throw new IOException("Linked plugin path");
        return full;
    }
    public static PluginManifest ReadManifest(string text)
    {
        if(text.Length>65536)throw new IOException("Manifest too large");
        var m=JsonSerializer.Deserialize<PluginManifest>(text.TrimStart('\uFEFF'),Json)??throw new IOException("Missing manifest");
        CheckId(m.Id);
        if(m.ApiVersion!=1)throw new IOException("Unsupported plugin API version");
        if(string.IsNullOrWhiteSpace(m.Name)||m.Name.Length>100||!Version.TryParse(m.Version,out _)||m.Commands==null||m.Settings==null||m.Permissions==null||m.Commands.Count>30||m.Settings.Count>20||m.Permissions.Count>10||(m.Description?.Length??0)>2000||(m.Author?.Length??0)>100)throw new IOException("Invalid manifest");
        if (m.Runtime is not ("Native" or "SharedDotNet" or "Appearance" or "WebPage")) throw new IOException("Unsupported plugin runtime");
        if (m.Runtime == "SharedDotNet" && m.DotNetMajor != Environment.Version.Major) throw new IOException("Plugin requires a different .NET runtime. Update LaunchPad or use a native package.");
        if(m.IconStyles==null||m.IconStyles.Count>8||m.IconStyles.Any(style=>style==null||!Regex.IsMatch(style.Id??"",@"^[a-z][a-z0-9-]{1,39}$")||string.IsNullOrWhiteSpace(style.Name)||style.Name.Length>60||style.Renderer is not ("Neumorphic" or "Declarative"))||m.IconStyles.Select(style=>style.Id).Distinct().Count()!=m.IconStyles.Count)throw new IOException("Invalid icon style contribution");
        foreach(var style in m.IconStyles) { if(style.Renderer=="Declarative")IconEffectDefinition.Validate(style.Effect); else if(style.Effect!=null)throw new IOException("Unexpected icon effect definition"); }
        if(m.Runtime=="Appearance"&&(m.Executable!=null||m.IconStyles.Count==0||m.HasWindow||m.SupportsHotkey||m.SearchPrefix!=null||m.Commands.Count!=0||m.Permissions.Count!=0||m.Settings.Count!=0))throw new IOException("Appearance plugins can only declare icon styles");
        if(m.Runtime is not ("Appearance" or "WebPage")&&(m.Executable==null || !m.Executable.EndsWith(m.Runtime == "SharedDotNet" ? ".dll" : ".exe",StringComparison.OrdinalIgnoreCase)))throw new IOException("Invalid plugin entry extension");
        if(m.Pages==null||m.Pages.Count>8||m.Pages.Any(p=>p==null||!Regex.IsMatch(p.Id??"",@"^[a-z][a-z0-9-]{1,39}$")||string.IsNullOrWhiteSpace(p.Name)||p.Name.Length>60)||m.Pages.Select(p=>p.Id).Distinct().Count()!=m.Pages.Count)throw new IOException("Invalid plugin pages");
        foreach(var page in m.Pages){SafePath(Path.GetTempPath(),page.Entry);if(!page.Entry.EndsWith(".html",StringComparison.OrdinalIgnoreCase))throw new IOException("Plugin page entry must be HTML");}
        if(m.Runtime=="WebPage") { if(m.Executable!=null||m.Pages.Count==0||m.IconStyles.Count!=0||m.Commands.Count!=0||m.Settings.Count!=0||m.Permissions.Any(p=>p!="category.files.read")||m.HasWindow||m.SupportsHotkey||m.SearchPrefix!=null)throw new IOException("WebPage packages can only declare local pages"); }
        else if(m.Pages.Count!=0)throw new IOException("Pages require WebPage runtime");
        if (m.Icon != null) { SafePath(Path.GetTempPath(), m.Icon); if (!new[]{".svg",".png"}.Contains(Path.GetExtension(m.Icon).ToLowerInvariant())) throw new IOException("Plugin icon must be SVG (legacy PNG is accepted)"); }
        if(m.Executable!=null)SafePath(Path.GetTempPath(),m.Executable);
        if(m.SearchPrefix!=null && (m.SearchPrefix.Length<1||m.SearchPrefix.Length>30))throw new IOException("Invalid search prefix");
        if(m.Permissions.Any(p=>p is not ("clipboard.write" or "files.open" or "context.read" or "category.files.read")))throw new IOException("Unknown permission");
        if(m.Commands.Any(c=>c==null||!Regex.IsMatch(c.Id??"",@"^[a-zA-Z0-9_-]{1,60}$")||string.IsNullOrWhiteSpace(c.Title)||c.Title.Length>100)||m.Commands.Select(c=>c.Id).Distinct().Count()!=m.Commands.Count)throw new IOException("Invalid commands");
        if(m.Settings.Any(s=>s==null||!Regex.IsMatch(s.Key??"",@"^[a-zA-Z0-9_-]{1,60}$")||string.IsNullOrWhiteSpace(s.Title)||s.Title.Length>100||(s.Default?.Length??0)>4096)||m.Settings.Select(s=>s.Key).Distinct().Count()!=m.Settings.Count)throw new IOException("Invalid settings");
        return m;
    }
    public string GetIconPath(PluginManifest manifest)
    {
        try{return manifest.Icon == null ? null : SafePath(Path.Combine(Packages, manifest.Id), manifest.Icon);}
        catch(IOException){return null;}
        catch(UnauthorizedAccessException){return null;}
    }

    public string GetPageResource(string id,string relative){CheckId(id);return SafePath(Packages,id+"/"+relative);}
    private PluginManifest Manifest(string id) { CheckId(id);return ReadManifest(File.ReadAllText(SafePath(Packages,id+"/plugin.json"))); }
    private PluginState State(string id)
    {
        string path=SafePath(Data,id+"/state.json");
        if(!File.Exists(path))return new();
        var state=JsonSerializer.Deserialize<PluginState>(File.ReadAllText(path),Json)??new();
        state.Settings??=new();state.Errors??=new();return state;
    }
    private void Save(string id,PluginState state)
    {
        _listCache = null;
        string path=SafePath(Data,id+"/state.json");Directory.CreateDirectory(Path.GetDirectoryName(path));
        File.WriteAllText(path+".tmp",JsonSerializer.Serialize(state,Json));File.Move(path+".tmp",path,true);
    }
    private List<InstalledPlugin> _listCache;
    private DateTime _listExpires;
    private void NotifyChanged()
    {
        lock (_gate) _listCache = null;
        Changed?.Invoke();
    }
    public List<InstalledPlugin> List()
    {
        lock(_gate)
        {
            if (_listCache != null && DateTime.UtcNow < _listExpires) return new(_listCache);
            if(!Directory.Exists(Packages))return new();
            var list=new List<InstalledPlugin>();
            foreach(var directory in Directory.EnumerateDirectories(Packages))
                try {string id=Path.GetFileName(directory);var manifest=Manifest(id);if(manifest.Id==id)list.Add(new(manifest,State(id)));} catch { }
            _listCache = list.OrderBy(p=>p.Manifest.Name).ToList();
            _listExpires = DateTime.UtcNow.AddSeconds(2);
            return new(_listCache);
        }
    }
    public void SetEnabled(string id,bool enabled)
    {
        lock(_gate){EnsureAvailable();Manifest(id);var state=State(id);state.Enabled=enabled;state.Failures=0;state.LastError=null;Save(id,state);if(!enabled&&_running.TryGetValue(id,out var source))source.Cancel();}
        NotifyChanged();
    }
    public void SetSetting(string id,string key,string value)
    {
        lock(_gate){EnsureAvailable();if(!Manifest(id).Settings.Any(s=>s.Key==key)||value.Length>4096)throw new IOException("Invalid setting");var state=State(id);state.Settings[key]=value;Save(id,state);}
        NotifyChanged();
    }
    public PluginManifest Inspect(string package)
    {
        using var zip=ZipFile.OpenRead(package);var entry=zip.GetEntry("plugin.json")??throw new IOException("plugin.json must be at package root");
        if(entry.Length>65536)throw new IOException("Manifest too large");using var reader=new StreamReader(entry.Open());var manifest=ReadManifest(reader.ReadToEnd());
        if(manifest.Icon?.EndsWith(".svg",StringComparison.OrdinalIgnoreCase)==true)
        {
            var icon=zip.GetEntry(manifest.Icon)??throw new IOException("Missing plugin SVG icon");if(icon.Length>65536)throw new IOException("Plugin SVG exceeds 64 KB");
            using var svg=new StreamReader(icon.Open());LaunchPad.Controls.PluginSvgGraphic.Parse(svg.ReadToEnd());
        }
        foreach(var page in manifest.Pages) { var pageEntry=zip.GetEntry(page.Entry);if(pageEntry==null||pageEntry.Length>2*1024*1024)throw new IOException("Missing or oversized plugin page"); }
        return manifest;
    }
    public void Install(string package)=>InstallAsync(package).GetAwaiter().GetResult();
    private static void CheckTree(string directory)
    {
        foreach(var item in Directory.EnumerateFileSystemEntries(directory))
        {if((File.GetAttributes(item)&FileAttributes.ReparsePoint)!=0)throw new IOException("Linked plugin path");if(Directory.Exists(item))CheckTree(item);}
    }
    private void Cleanup(string directory)
    {
        try{if(Directory.Exists(directory)){CheckTree(directory);Directory.Delete(directory,true);}}catch(IOException){/* Retain an inert rollback directory if another process has a file open. */}
    }
    public async Task InstallAsync(string package)
    {
        var manifest=Inspect(package);string destination=SafePath(Packages,manifest.Id);
        string staging=SafePath(_root,"staging-"+Guid.NewGuid().ToString("N"));Directory.CreateDirectory(staging);
        var serial=Serial(manifest.Id);bool acquired=false,changing=false;
        try
        {
            using(var zip=ZipFile.OpenRead(package))
            {
                if(zip.Entries.Count>4096||new FileInfo(package).Length>200L*1024*1024)throw new IOException("Plugin too large");
                long total=0;var names=new HashSet<string>(StringComparer.OrdinalIgnoreCase);
                foreach(var entry in zip.Entries)
                {
                    if(entry.Name.Length==0)continue;
                    if(((entry.ExternalAttributes>>16)&0xF000)==0xA000||!names.Add(entry.FullName)||(total+=entry.Length)>512L*1024*1024)throw new IOException("Invalid plugin archive");
                    string file=SafePath(staging,entry.FullName);Directory.CreateDirectory(Path.GetDirectoryName(file));
                    using var input=entry.Open();using var output=File.Create(file);var buffer=new byte[81920];long written=0;int count;
                    while((count=input.Read(buffer))>0){written+=count;if(written>entry.Length)throw new IOException("Invalid archive size");output.Write(buffer,0,count);}
                    if(written!=entry.Length)throw new IOException("Incomplete plugin archive");
                }
            }
            var installed=ReadManifest(File.ReadAllText(Path.Combine(staging,"plugin.json")));
            if(JsonSerializer.Serialize(installed,Json)!=JsonSerializer.Serialize(manifest,Json)||(installed.Runtime is not ("Appearance" or "WebPage")&&!File.Exists(SafePath(staging,installed.Executable))))throw new IOException("Missing or changed plugin entry");
            foreach(var page in installed.Pages)if(!File.Exists(SafePath(staging,page.Entry)))throw new IOException("Missing plugin page");
            if(installed.Icon?.EndsWith(".svg",StringComparison.OrdinalIgnoreCase)==true)LaunchPad.Controls.PluginSvgGraphic.Parse(File.ReadAllText(SafePath(staging,installed.Icon)));
            lock(_gate)
            {
                EnsureAvailable();
                if(Directory.Exists(destination)&&Version.Parse(manifest.Version)<Version.Parse(Manifest(manifest.Id).Version))throw new IOException("不能用旧版本覆盖已安装的新版插件。");
                if(!_changing.Add(manifest.Id))throw new IOException("插件正在更新，请稍后重试。");changing=true;
                if(_running.TryGetValue(manifest.Id,out var running))running.Cancel();
            }
            acquired=await serial.WaitAsync(TimeSpan.FromSeconds(12)).ConfigureAwait(false);if(!acquired)throw new IOException("插件尚未停止，请关闭插件窗口后重试。");
            lock(_gate)
            {
                string rollback=SafePath(_root,"rollback-"+Guid.NewGuid().ToString("N"));bool replaced=Directory.Exists(destination);
                if(replaced){CheckTree(destination);Directory.Move(destination,rollback);}
                try
                {
                    Directory.CreateDirectory(Packages);Directory.Move(staging,destination);
                    var state=State(manifest.Id);if(!replaced)state.Enabled=false;state.Failures=0;state.LastError=null;Save(manifest.Id,state);
                }
                catch
                {
                    if(Directory.Exists(destination))Directory.Move(destination,staging);
                    if(replaced&&Directory.Exists(rollback))Directory.Move(rollback,destination);
                    throw;
                }
                if(replaced)Cleanup(rollback);
            }
        }
        finally{if(acquired)serial.Release();if(changing){lock(_gate)_changing.Remove(manifest.Id);}Cleanup(staging);}
        NotifyChanged();
    }
    public void Uninstall(string id)=>UninstallAsync(id).GetAwaiter().GetResult();
    public async Task UninstallAsync(string id)
    {
        CheckId(id);var serial=Serial(id);bool acquired=false;
        lock(_gate){EnsureAvailable();Manifest(id);if(!_changing.Add(id))throw new IOException("插件正在更新，请稍后重试。");if(_running.TryGetValue(id,out var running))running.Cancel();}
        try
        {
            acquired=await serial.WaitAsync(TimeSpan.FromSeconds(12)).ConfigureAwait(false);if(!acquired)throw new IOException("插件尚未停止，请关闭插件窗口后重试。");
            lock(_gate)
            {
                var path=SafePath(Packages,id);CheckTree(path);
                var state=State(id);state.Enabled=false;Save(id,state);
                var retired=SafePath(_root,"removed-"+Guid.NewGuid().ToString("N"));Directory.Move(path,retired);Cleanup(retired);
            }
        }
        finally{if(acquired)serial.Release();lock(_gate)_changing.Remove(id);}
        NotifyChanged();
    }
    public async Task<Response> Invoke(string id,Request request,CancellationToken cancellation=default)
    {
        SemaphoreSlim serial;lock(_gate){if(!_locks.TryGetValue(id,out serial))_locks[id]=serial=new(1);}
        _shutdown.Token.ThrowIfCancellationRequested();
        await serial.WaitAsync(cancellation);
        try
        {
            if (request.Method == "window") return await Run(id, request, cancellation);
            await _slots.WaitAsync(cancellation);
            try {return await Run(id,request,cancellation);} finally {_slots.Release();}
        }
        finally {serial.Release();}
    }
    private async Task<Response> Run(string id,Request request,CancellationToken cancellation)
    {
        using var timeout=CancellationTokenSource.CreateLinkedTokenSource(cancellation,_shutdown.Token);if (request.Method != "window") timeout.CancelAfter(TimeSpan.FromSeconds(8));
        PluginManifest manifest;PluginState state;
        lock(_gate)
        {
            _shutdown.Token.ThrowIfCancellationRequested();
            EnsureAvailable();if(_changing.Contains(id))throw new IOException("Plugin is being updated");manifest=Manifest(id);if(manifest.Runtime is "Appearance" or "WebPage")throw new IOException("Appearance plugins have no executable entry");state=State(id);if(!state.Enabled)throw new IOException("Plugin disabled");
            _running[id]=timeout;
        }
        using var process=new Process();
        try
        {
            request.Id=Guid.NewGuid().ToString("N");request.ApiVersion=1;
            if(request.Method == "window" && !manifest.HasWindow) throw new IOException("Plugin has no window entry");
            if(request.Method is not ("search" or "execute" or "window"))throw new IOException("Unknown plugin method");
            if(request.Method=="execute"&&!manifest.Commands.Any(c=>c.Id==request.Command))throw new IOException("Unknown plugin command");
            if(!manifest.Permissions.Contains("context.read"))request.ContextPath=null;
            request.Settings=manifest.Settings.ToDictionary(s=>s.Key,s=>state.Settings.GetValueOrDefault(s.Key,s.Default??""));
            request.DataDirectory=SafePath(Data,id+"/files");Directory.CreateDirectory(request.DataDirectory);
            var start=new ProcessStartInfo(SafePath(Path.Combine(Packages,id),manifest.Executable)){UseShellExecute=false,CreateNoWindow=true,WindowStyle=ProcessWindowStyle.Hidden,RedirectStandardInput=true,RedirectStandardOutput=true,RedirectStandardError=true,StandardInputEncoding=new UTF8Encoding(false),StandardOutputEncoding=Encoding.UTF8,StandardErrorEncoding=Encoding.UTF8,WorkingDirectory=Path.Combine(Packages,id)};
            if (manifest.Runtime == "SharedDotNet")
            {
                string entryAssembly = start.FileName;
                start.FileName = Path.Combine(LaunchPad.Services.ApplicationLayout.InstallDirectory, "LaunchPad.exe");
                if (!File.Exists(start.FileName)) throw new IOException("Missing LaunchPad worker executable");
                if (Path.GetFileNameWithoutExtension(start.FileName).Equals("dotnet", StringComparison.OrdinalIgnoreCase))
                    start.ArgumentList.Add(typeof(PluginService).Assembly.Location);
                start.ArgumentList.Add("--plugin-worker");
                start.ArgumentList.Add(entryAssembly);
            }
            if (request.Method == "window") start.WindowStyle = ProcessWindowStyle.Normal;
            process.StartInfo=start;if(!process.Start())throw new IOException("Plugin failed to start");
            lock(_gate)_activeProcesses.Add(id);RunningChanged?.Invoke();
            using var kill=timeout.Token.Register(()=>{try{if(!process.HasExited)process.Kill(true);}catch{}});
            var errors=Drain(process.StandardError,timeout.Token);
            var output=ReadLine(process.StandardOutput,timeout.Token);
            var payload=JsonSerializer.Serialize(request,Json);if(payload.Length>262144)throw new IOException("Request too large");
            await process.StandardInput.WriteLineAsync(payload.AsMemory(),timeout.Token);process.StandardInput.Close();
            var text=await output;
            // Plugins are one-request workers. Do not wait forever for a plugin to exit after responding.
            try {if(!process.HasExited)process.Kill(true);}catch{}
            await process.WaitForExitAsync(timeout.Token);await errors;
            var response=JsonSerializer.Deserialize<Response>(text,Json)??throw new IOException("Empty plugin response");
            if(response.Id!=request.Id||response.ApiVersion!=1||response.Results==null||response.Results.Count>20||response.Results.Any(r=>r==null||string.IsNullOrWhiteSpace(r.Title)||r.Title.Length>200||(r.Description?.Length??0)>2000||(r.Value?.Length??0)>65536||!manifest.Commands.Any(c=>c.Id==r.Command))||(response.Message?.Length??0)>4096||(response.Value?.Length??0)>65536)throw new IOException("Invalid plugin response");
            if(response.Action!=null && (request.Method!="execute" || response.Action switch {"clipboard"=>!manifest.Permissions.Contains("clipboard.write"),"open"=>!manifest.Permissions.Contains("files.open"),_=>true}))throw new IOException("Plugin action not permitted");
            lock(_gate){var latest=State(id);if(!latest.Enabled)throw new OperationCanceledException("Plugin disabled");latest.Failures=0;Save(id,latest);}return response;
        }
        catch(Exception ex)
        {
            if(!cancellation.IsCancellationRequested && !_shutdown.IsCancellationRequested)
                lock(_gate){var latest=State(id);if(!_maintenance&&latest.Enabled&&!_changing.Contains(id)){latest.Failures++;latest.LastError=ex is OperationCanceledException?"Plugin timed out":ex.Message;latest.Errors.Add(DateTimeOffset.Now.ToString("u")+" "+latest.LastError);latest.Errors=latest.Errors.TakeLast(20).ToList();if(latest.Failures>=3)latest.Enabled=false;Save(id,latest);}}
            throw;
        }
        finally
        {
            try{if(process.Id>0&&!process.HasExited)process.Kill(true);}catch{}
            bool changed;lock(_gate){_running.Remove(id);changed=_activeProcesses.Remove(id);}
            if(changed)RunningChanged?.Invoke();
        }
    }
    private static async Task<string> ReadLine(StreamReader reader,CancellationToken token)
    {
        var text=new StringBuilder();char[] buffer=new char[1];
        while(await reader.ReadAsync(buffer.AsMemory(),token)>0){if(buffer[0]=='\n')return text.ToString();text.Append(buffer[0]);if(text.Length>262144)throw new IOException("Plugin response too large");}
        throw new IOException("Plugin exited without a response");
    }
    private static async Task Drain(StreamReader reader,CancellationToken token)
    {
        char[] buffer=new char[4096];while(await reader.ReadAsync(buffer.AsMemory(),token)>0){} // Drain to prevent stderr pipe deadlocks; never retain unbounded output.
    }
    public async Task<List<PluginSearchResult>> Search(string query,CancellationToken token)
    {
        var plugins=List().Where(p=>p.State.Enabled&&!string.IsNullOrEmpty(p.Manifest.SearchPrefix)&&query.StartsWith(p.Manifest.SearchPrefix,StringComparison.OrdinalIgnoreCase)).ToList();
        var results=await Task.WhenAll(plugins.Select(async p=>{try{var r=await Invoke(p.Manifest.Id,new(){Method="search",Query=query[p.Manifest.SearchPrefix.Length..].Trim()},token);return r.Results.Select(item=>new PluginSearchResult(p.Manifest.Id,p.Manifest.Name,item)).ToList();}catch{token.ThrowIfCancellationRequested();return new List<PluginSearchResult>();}}));
        return results.SelectMany(r=>r).Take(20).ToList();
    }
}
