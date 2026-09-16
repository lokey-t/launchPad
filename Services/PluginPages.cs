using System.IO;
using System.Security.Cryptography;
using System.Text;
using LaunchPad.Plugins;
namespace LaunchPad.Services;
public sealed record AvailablePluginPage(string Key,InstalledPlugin Plugin,PluginPage Page);
public static class PluginPages
{
    public static List<AvailablePluginPage> List()=>PluginService.Current.List().Where(p=>p.State.Enabled).SelectMany(p=>p.Manifest.Pages.Select(page=>new AvailablePluginPage($"plugin:{p.Manifest.Id}:{page.Id}",p,page))).ToList();
    public static string Origin(string plugin,string category)=>"https://p"+Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(plugin+":"+category))).ToLowerInvariant()[..32]+".launchpad.invalid";
    public const string Policy="default-src 'none'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self'; media-src 'none'; connect-src 'none'; frame-src 'none'; worker-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'";
    public static (byte[] Bytes,string Mime) ReadResource(PluginService service,string plugin,string origin,string address)
    {
        if(!Uri.TryCreate(address,UriKind.Absolute,out var uri)||uri.GetLeftPart(UriPartial.Authority)!=origin||uri.UserInfo.Length!=0)throw new IOException("Blocked page resource");
        string relative=Uri.UnescapeDataString(uri.AbsolutePath).TrimStart('/');
        string mime=Path.GetExtension(relative).ToLowerInvariant() switch {".html"=>"text/html; charset=utf-8",".css"=>"text/css; charset=utf-8",".js"=>"text/javascript; charset=utf-8",".json"=>"application/json",".png"=>"image/png",".jpg" or ".jpeg"=>"image/jpeg",".webp"=>"image/webp",".svg"=>"image/svg+xml",".woff2"=>"font/woff2",_=>throw new IOException("Unsupported page resource")};
        string path=service.GetPageResource(plugin,relative);var info=new FileInfo(path);if(!info.Exists||info.Length>8*1024*1024)throw new IOException("Missing or oversized page resource");return(File.ReadAllBytes(path),mime);
    }
}
