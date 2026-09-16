using System.IO;
using LaunchPad.Models;
using LaunchPad.Plugins;
namespace LaunchPad.Services;

public sealed record CategoryFileInfo(string id,string name,string kind,string folderId,string extension,long? size,bool readable);
public sealed record CategoryFileChunk(string id,long offset,long size,string base64,bool eof);
/// <summary>The page supplies entry IDs only. Paths always come from the current, still-bound category.</summary>
public sealed class CategoryPageFiles
{
    public const string ReadPermission="category.files.read";
    private readonly PluginService _plugins;
    private readonly Func<LauncherConfig> _config;
    private readonly AppCategory _category;
    private readonly AvailablePluginPage _page;
    public CategoryPageFiles(PluginService plugins,Func<LauncherConfig> config,AppCategory category,AvailablePluginPage page){_plugins=plugins;_config=config;_category=category;_page=page;}
    public bool Allowed {get{try{Authorize();return true;}catch(UnauthorizedAccessException){return false;}}}
    private void Authorize()
    {
        var plugin=_plugins.List().FirstOrDefault(p=>p.Manifest.Id==_page.Plugin.Manifest.Id);
        if(!_config().Categories.Contains(_category)||_category.PluginPage!=_page.Key||plugin?.State.Enabled!=true||!plugin.Manifest.Permissions.Contains(ReadPermission)||!plugin.Manifest.Pages.Any(p=>p.Id==_page.Page.Id))throw new UnauthorizedAccessException("File access not granted");
    }
    private IEnumerable<(AppEntry Entry,string Folder)> Entries()
    {
        foreach(var entry in _category.Entries){yield return(entry,null);if(entry is AppFolder folder)foreach(var item in folder.Items)yield return(item,folder.Id);}
    }
    private static string SafeFile(string path)
    {
        if(string.IsNullOrWhiteSpace(path)||!Path.IsPathFullyQualified(path))throw new IOException("Unavailable file");
        string full=Path.GetFullPath(path);
        for(string part=full;part!=null;part=Path.GetDirectoryName(part))if((File.GetAttributes(part)&FileAttributes.ReparsePoint)!=0)throw new IOException("Linked paths are not readable");
        return full;
    }
    public async Task<object> ListAsync(int offset,int limit)
    {
        Authorize();if(offset<0||limit<1||limit>100)throw new ArgumentException("Invalid page range");
        var entries=Entries().Skip(offset).Take(limit+1).Select(x=>(x.Entry.Id,x.Entry.Name,x.Folder,Path:(x.Entry as AppItem)?.Path,Virtual:x.Entry is AppFolder)).ToArray();
        var items=await Task.Run(()=>entries.Take(limit).Select(item=>
        {
            if(item.Virtual)return new CategoryFileInfo(item.Id,item.Name,"folder",item.Folder,"",null,false);
            string kind="missing";long? size=null;bool readable=false;
            try {string path=SafeFile(item.Path);if(Directory.Exists(path))kind="directory";else {var info=new FileInfo(path);if(info.Exists){kind="file";size=info.Length;readable=true;}}}catch(IOException){}catch(UnauthorizedAccessException){}catch(ArgumentException){}
            return new CategoryFileInfo(item.Id,item.Name,kind,item.Folder,Path.GetExtension(item.Path??""),size,readable);
        }).ToArray());
        Authorize();items=items.Where(item=>Entries().Any(x=>x.Entry.Id==item.id&&(x.Entry as AppItem)?.Path==entries.First(e=>e.Id==item.id).Path)).ToArray();return new {items,nextOffset=entries.Length>limit?(int?)(offset+limit):null};
    }
    public async Task<CategoryFileChunk> ReadAsync(string id,long offset,int count,CancellationToken token)
    {
        Authorize();if(id==null||id.Length>128||offset<0||count<1||count>65536)throw new ArgumentException("Invalid file range");
        var entry=Entries().Select(e=>e.Entry).OfType<AppItem>().FirstOrDefault(e=>e.Id==id)??throw new UnauthorizedAccessException("Entry is not in this category");
        string original=entry.Path;
        var result=await Task.Run(async()=>
        {
            string path=SafeFile(original);
            await using var file=new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.Read,65536,FileOptions.Asynchronous|FileOptions.RandomAccess);
            long size=file.Length;if(offset>size)throw new ArgumentException("Offset exceeds file size");file.Position=offset;byte[] bytes=new byte[(int)Math.Min(count,size-offset)];int read=0;
            while(read<bytes.Length){int n=await file.ReadAsync(bytes.AsMemory(read),token);if(n==0)break;read+=n;}
            token.ThrowIfCancellationRequested();SafeFile(original);
            return new CategoryFileChunk(id,offset,size,Convert.ToBase64String(bytes,0,read),offset+read>=size);
        },token);
        token.ThrowIfCancellationRequested();Authorize();
        if(!Entries().Select(e=>e.Entry).OfType<AppItem>().Any(e=>e.Id==id&&e.Path==original))throw new UnauthorizedAccessException("Entry moved or changed");
        return result;
    }
}
