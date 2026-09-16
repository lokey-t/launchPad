using System.IO;
using System.Text.Json;
using System.Windows;
using System.Windows.Controls;
using Microsoft.Web.WebView2.Core;
using Microsoft.Web.WebView2.Wpf;
using LaunchPad.Models;
using LaunchPad.Services;
namespace LaunchPad.Controls;
public sealed class PluginCategoryPage : Grid, IDisposable
{
    private readonly WebView2CompositionControl _view=new(){DefaultBackgroundColor=System.Drawing.Color.Transparent,AllowExternalDrop=false};
    private readonly AvailablePluginPage _page;
    private readonly AppCategory _category;
    private readonly Func<ThemeProfile> _theme;
    private readonly Func<LauncherConfig> _config;
    private readonly string _origin;
    private bool _disposed;
    private int _pendingResources;
    private long _servedBytes;
    private long _lastReady;
    private readonly CategoryPageFiles _files;
    private CancellationTokenSource _fileLifetime=new();
    private bool _active=true;
    private int _activityVersion;
    public bool IsReady {get;private set;}
    public bool IsDisposed=>_disposed;
    public bool IsPageActive=>_active;
    private int _pendingFiles;
    public event Action<string> Failed;
    public event Action Ready;
    public PluginCategoryPage(AvailablePluginPage page,AppCategory category,Func<ThemeProfile> theme,Func<LauncherConfig> config)
    {
        _page=page;_category=category;_theme=theme;_config=config;_origin=PluginPages.Origin(page.Plugin.Manifest.Id,category.Id);
        _files=new CategoryPageFiles(Plugins.PluginService.Current,config,category,page);
        Children.Add(_view);ClipToBounds=true;SizeChanged+=(_,_)=>SendContext();
        PluginPageStorage.Register(this);
    }
    public async Task StartAsync()
    {
        try
        {
            var environment=await PageWebEnvironments.GetAsync(_page.Plugin.Manifest.Id);
            if(_disposed)return;
            await _view.EnsureCoreWebView2Async(environment);if(_disposed)return;
            var core=_view.CoreWebView2;
            string storageRestore = PluginPageStorage.PathFor(_page.Plugin.Manifest.Id, _origin, true);
            string restoreScript = null;
            if (File.Exists(storageRestore))
                restoreScript = await core.AddScriptToExecuteOnDocumentCreatedAsync(PluginPageStorage.RestoreScript(storageRestore, _origin));
            core.NavigationCompleted += (_, e) =>
            {
                if (e.IsSuccess && restoreScript != null)
                { core.RemoveScriptToExecuteOnDocumentCreated(restoreScript); restoreScript = null; File.Delete(storageRestore); }
            };
            core.Settings.AreHostObjectsAllowed=false;core.Settings.AreDevToolsEnabled=false;core.Settings.AreDefaultContextMenusEnabled=false;core.Settings.AreBrowserAcceleratorKeysEnabled=false;core.Settings.IsStatusBarEnabled=false;core.Settings.IsPasswordAutosaveEnabled=false;core.Settings.IsGeneralAutofillEnabled=false;
            core.PermissionRequested+=(_,e)=>e.State=CoreWebView2PermissionState.Deny;
            core.NewWindowRequested+=(_,e)=>e.Handled=true;
            core.DownloadStarting+=(_,e)=>{e.Cancel=true;e.Handled=true;};
            core.NavigationStarting+=(_,e)=>{if(!Uri.TryCreate(e.Uri,UriKind.Absolute,out var uri)||uri.GetLeftPart(UriPartial.Authority)!=_origin)e.Cancel=true;};
            core.FrameNavigationStarting+=(_,e)=>e.Cancel=true;
            core.AddWebResourceRequestedFilter("*",CoreWebView2WebResourceContext.All,CoreWebView2WebResourceRequestSourceKinds.All);
            core.WebResourceRequested+=async(_,e)=>
            {
                if(_pendingResources>=8||_servedBytes>=64L*1024*1024){e.Response=environment.CreateWebResourceResponse(new MemoryStream(),429,"Resource limit","");return;}
                var deferral=e.GetDeferral();++_pendingResources;
                try
                {
                    if(e.Request.Method!="GET")throw new IOException("Blocked method");
                    string uri=e.Request.Uri;
                    var resource=await Task.Run(()=>PluginPages.ReadResource(Plugins.PluginService.Current,_page.Plugin.Manifest.Id,_origin,uri));
                    if(_disposed)return;
                    _servedBytes+=resource.Bytes.Length;if(_servedBytes>64L*1024*1024)throw new IOException("Resource limit");
                    e.Response=environment.CreateWebResourceResponse(new MemoryStream(resource.Bytes),200,"OK","Content-Type: "+resource.Mime+"\r\nContent-Security-Policy: "+PluginPages.Policy+"\r\nX-Content-Type-Options: nosniff\r\nCache-Control: no-store");
                }
                catch {if(!_disposed)e.Response=environment.CreateWebResourceResponse(new MemoryStream(),403,"Blocked","Content-Security-Policy: default-src 'none'");}
                finally {--_pendingResources;try{deferral.Dispose();}catch(InvalidOperationException){}catch(System.Runtime.InteropServices.COMException){}}
            };
            core.WebMessageReceived+=PageMessage;
            core.NavigationCompleted+=(_,e)=>{if(_disposed)return;if(e.IsSuccess&&e.HttpStatusCode<400){IsReady=true;SendContext();Ready?.Invoke();}else Failed?.Invoke(AppLanguage.T("页面加载失败，已恢复文件列表。"));};
            core.ProcessFailed+=(_,_)=>{if(!_disposed)Failed?.Invoke(AppLanguage.T("页面运行中断，已恢复文件列表。"));};
            await core.AddScriptToExecuteOnDocumentCreatedAsync("for(const name of ['RTCPeerConnection','webkitRTCPeerConnection'])Object.defineProperty(window,name,{value:undefined,writable:false,configurable:false});");
            if(_disposed)return;
            core.Navigate(_origin+"/"+_page.Page.Entry);
        }
        catch(Exception ex) {System.Diagnostics.Trace.TraceError("Plugin page startup: {0}",ex);if(!_disposed)Failed?.Invoke(AppLanguage.T("页面无法启动，请确认已安装 Microsoft Edge WebView2 运行时。"));}
    }
    public async Task CaptureStorageAsync()
    {
        if (_disposed || !IsReady || _view.CoreWebView2 == null) return;
        try
        {
            var json = await _view.CoreWebView2.CallDevToolsProtocolMethodAsync("DOMStorage.getDOMStorageItems",
                JsonSerializer.Serialize(new { storageId = new { securityOrigin = _origin, isLocalStorage = true } })).WaitAsync(TimeSpan.FromSeconds(5));
            if (!_disposed) PluginPageStorage.Write(_page.Plugin.Manifest.Id, _origin, json);
        }
        catch (Exception) when (_disposed) { }
    }
    private async void PageMessage(object sender,CoreWebView2WebMessageReceivedEventArgs e)
    {
        if(_disposed||!_active||!e.Source.StartsWith(_origin+"/",StringComparison.Ordinal)||e.WebMessageAsJson.Length>2048)return;
        string requestId=null;int activity=_activityVersion;
        try
        {
            using var json=JsonDocument.Parse(e.WebMessageAsJson);var root=json.RootElement;string type=root.GetProperty("type").GetString();
            if(type=="ready"){if(Environment.TickCount64-_lastReady>200){_lastReady=Environment.TickCount64;SendContext();}return;}
            if(type is not ("files.list" or "files.read"))return;
            requestId=root.GetProperty("requestId").GetString();if(string.IsNullOrEmpty(requestId)||requestId.Length>80)return;
            if(_pendingFiles>=4){Reply(requestId,null,"busy");return;}
            ++_pendingFiles;
            try
            {
                object result=type=="files.list"?await _files.ListAsync(root.TryGetProperty("offset",out var start)?start.GetInt32():0,root.TryGetProperty("limit",out var limit)?limit.GetInt32():100):await _files.ReadAsync(root.GetProperty("id").GetString(),root.TryGetProperty("offset",out var offset)?offset.GetInt64():0,root.TryGetProperty("count",out var count)?count.GetInt32():65536,_fileLifetime.Token);
                if(activity==_activityVersion)Reply(requestId,result,null);
            }
            finally {--_pendingFiles;}
        }
        catch(OperationCanceledException){}
        catch(UnauthorizedAccessException){Reply(requestId,null,"access_denied");}
        catch(IOException){Reply(requestId,null,"file_unavailable");}
        catch(Exception ex) when(ex is JsonException or InvalidOperationException or KeyNotFoundException or ArgumentException or FormatException or OverflowException){Reply(requestId,null,"invalid_request");}
    }
    private void Reply(string id,object result,string error)
    {
        if(_disposed||!_active||id==null)return;
        try{_view.CoreWebView2?.PostWebMessageAsJson(JsonSerializer.Serialize(new{type="files.result",requestId=id,ok=error==null,result,error}));}catch(InvalidOperationException){}
    }
    public void SendContext()
    {
        if(_disposed||!_active||_view.CoreWebView2==null)return;
        try {var theme=_theme();_view.CoreWebView2.PostWebMessageAsJson(JsonSerializer.Serialize(new{type="context",apiVersion=1,category=new{id=_category.Id,name=_category.Name},language=_config().Language,theme=new{surface=theme.Surface,accent=theme.Accent,text=theme.Text,mode=theme.BaseTheme},motion=MotionService.Duration(_config(),1)>0,viewport=new{width=ActualWidth,height=ActualHeight},active=true,capabilities=new{categoryFilesRead=_files.Allowed}}));}catch(InvalidOperationException){}
    }
    public void ActivatePage()
    {
        if(_disposed)return;
        ++_activityVersion;_active=true;
        if(_fileLifetime.IsCancellationRequested){_fileLifetime.Dispose();_fileLifetime=new();}
        Visibility=Visibility.Visible;
        try{_view.CoreWebView2?.Resume();_view.CoreWebView2?.PostWebMessageAsJson("{\"type\":\"visibility\",\"active\":true}");}catch(InvalidOperationException){}catch(System.Runtime.InteropServices.COMException){}
        SendContext();
    }
    public async Task<bool> PausePageAsync()
    {
        if(_disposed)return false;
        int version=++_activityVersion;_active=false;_fileLifetime.Cancel();
        try{_view.CoreWebView2?.PostWebMessageAsJson("{\"type\":\"visibility\",\"active\":false}");}catch(InvalidOperationException){}
        Visibility=Visibility.Hidden;
        await System.Windows.Threading.Dispatcher.Yield(System.Windows.Threading.DispatcherPriority.Background);
        if(_disposed||version!=_activityVersion)return true;
        try
        {
            bool suspended=_view.CoreWebView2!=null&&await _view.CoreWebView2.TrySuspendAsync();
            if(!_disposed&&_active)_view.CoreWebView2?.Resume();
            return version!=_activityVersion||suspended;
        }
        catch(InvalidOperationException){return _disposed||version!=_activityVersion;}
        catch(System.Runtime.InteropServices.COMException){return _disposed||version!=_activityVersion;}
    }
    public void Dispose(){if(_disposed)return;PluginPageStorage.Unregister(this);try{if(IsReady)File.Delete(PluginPageStorage.PathFor(_page.Plugin.Manifest.Id,_origin));}catch(IOException){}catch(UnauthorizedAccessException){}try{_view.CoreWebView2?.PostWebMessageAsJson("{\"type\":\"visibility\",\"active\":false}");}catch{} _disposed=true;_active=false;++_activityVersion;_fileLifetime.Cancel();_view.Dispose();Children.Clear();}
}
