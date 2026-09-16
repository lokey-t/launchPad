using System.IO;
using Microsoft.Web.WebView2.Core;
namespace LaunchPad.Services;
/// <summary>Prepares browser environments only; warming never loads plugin scripts or reads category files.</summary>
public static class PageWebEnvironments
{
    private static readonly Dictionary<string,Task<CoreWebView2Environment>> Environments=new();
    public static Task<CoreWebView2Environment> GetAsync(string pluginId)
    {
        if(BackupService.Suspended) throw new IOException("Plugin restore is in progress.");
        string path=Path.Combine(ConfigService.DataDirectory,"Plugins","WebProfiles",pluginId);
        if(Environments.TryGetValue(path,out var task)&&!task.IsFaulted&&!task.IsCanceled)return task;
        if(Environments.Count>=3)Environments.Remove(Environments.Keys.First());
        return Environments[path]=CoreWebView2Environment.CreateAsync(null,path);
    }
    public static async Task ReleaseAsync(Action releaseViews = null)
    {
        var tasks=Environments.Values.ToArray(); Environments.Clear();
        var processes=new List<System.Diagnostics.Process>();
        foreach(var task in tasks)
        {
            try
            {
                var env=await task;
                foreach(var info in env.GetProcessInfos())
                    try { processes.Add(System.Diagnostics.Process.GetProcessById(info.ProcessId)); }
                    catch(ArgumentException) { }
            }
            catch(Exception e) when(e is InvalidOperationException or System.Runtime.InteropServices.COMException) { }
        }
        releaseViews?.Invoke();
        try
        {
            await Task.WhenAll(processes.Select(p=>p.WaitForExitAsync())).WaitAsync(TimeSpan.FromSeconds(12));
            await Task.Delay(200); // Allow profile file handles to finish closing.
        }
        catch(TimeoutException) { throw new IOException("Plugin browser is still closing. Please retry."); }
        finally { foreach(var process in processes) process.Dispose(); }
    }
    public static async Task WarmAsync(IEnumerable<string> plugins)
    {
        foreach(string id in plugins.Distinct().Take(3))try{if(BackupService.Suspended)return;await GetAsync(id);}catch{/* Visible opening supplies the actionable error and retry. */}
    }
}
