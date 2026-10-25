using System.IO;using System.Text;using LaunchPad.Services;
class Program {
static void Check(bool ok,string label){if(!ok)throw new Exception(label);Console.WriteLine("PASS "+label);}
[STAThread]static void Main(){try{
var root=Path.Combine(Path.GetTempPath(),"LaunchPad-SteamIcons-"+Guid.NewGuid().ToString("N"));Directory.CreateDirectory(root);
var icon=Path.Combine(root,"游戏图标.ico");File.Copy("Assets/app.ico",icon);
var link=Path.Combine(root,"Game.url");
string content="[InternetShortcut]\nURL=steam://rungameid/250820\nIconIndex=0\nIconFile=\"游戏图标.ico\"\n".Replace("\n","\r\n");
File.WriteAllText(link,content,Encoding.UTF8);
Check(InternetShortcutIconService.ReadLocation(link)?.Path==icon,"quoted relative icon path resolves for Steam URL");
Check(IconService.GetIcon(link)!=null && IconService.GetIcon(link).IsFrozen,"Steam URL loads its game icon");
File.WriteAllText(link,content,Encoding.Unicode);Check(InternetShortcutIconService.TryLoad(link)!=null,"UTF-16 Steam shortcuts load icons");
Check(File.ReadAllText(link).Contains("steam://rungameid/250820"),"game launch URL remains unchanged");
File.WriteAllText(link,"[InternetShortcut]\nIconFile=https://example.com/icon.ico");Check(InternetShortcutIconService.TryLoad(link)==null,"remote icons are not fetched");
File.WriteAllText(link,"[InternetShortcut]\nIconFile=missing.ico");Check(InternetShortcutIconService.TryLoad(link)==null,"missing icon fails safely");
_ = IconService.GetIcon(link);File.Copy(icon,Path.Combine(root,"missing.ico"));Check(IconService.GetIcon(link)==IconService.LoadCustomImage(Path.Combine(root,"missing.ico")),"restored icon replaces fallback without restart");
typeof(ConfigService).GetProperty("DataDirectory",System.Reflection.BindingFlags.Static|System.Reflection.BindingFlags.NonPublic)!.SetValue(null,root);
File.WriteAllText(link,content,Encoding.UTF8);
var imported=ShortcutImportService.Create(link,false);
Check(imported.Path=="steam://rungameid/250820" && imported.Name=="Game","URL imported as actual target even when LNK resolution is disabled");
Check(File.Exists(imported.CustomIconPath),"game icon is preserved in managed assets");
Check(ShortcutImportService.SameTarget(link,imported.Path),"original shortcut and imported URL deduplicate");
File.Delete(link);File.Delete(icon);
Check(IconService.GetIcon(imported)!=null && imported.Path=="steam://rungameid/250820","deleting original shortcut and source icon does not break imported target or icon");
File.WriteAllText(link,"[InternetShortcut]\nURL=https://example.com/Game?key=A#one");
Check(ShortcutImportService.Create(link,true).Path=="https://example.com/Game?key=A#one","web URL query and fragment are preserved");
Check(!ShortcutImportService.SameTarget("https://example.com/Game","https://example.com/game"),"case-sensitive web paths remain distinct");
File.WriteAllText(link,"[InternetShortcut]\nURL=not a url");bool rejected=false;try{ShortcutImportService.Create(link,true);}catch(InvalidDataException){rejected=true;}Check(rejected,"invalid URL is not silently kept as a shortcut");
var lnk=Path.Combine(root,"Application.lnk");
object shellObject=Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell")!);object shortcutObject=null;
try {
 dynamic shell=shellObject;shortcutObject=shell.CreateShortcut(lnk);dynamic shortcut=shortcutObject;
 shortcut.TargetPath=Environment.ProcessPath;shortcut.Arguments="--shortcut-test";shortcut.WorkingDirectory=root;shortcut.Save();
}finally{if(shortcutObject!=null)System.Runtime.InteropServices.Marshal.FinalReleaseComObject(shortcutObject);System.Runtime.InteropServices.Marshal.FinalReleaseComObject(shellObject);}
var saved=File.ReadAllBytes(lnk);
foreach(bool legacySetting in new[]{true,false}) {
 var shortcutItem=ShortcutImportService.Create(lnk,legacySetting);
 Check(shortcutItem.Path!=lnk && shortcutItem.Path.EndsWith(".lnk") && File.ReadAllBytes(shortcutItem.Path).SequenceEqual(saved) && shortcutItem.Args==null && shortcutItem.WorkingDirectory==null,"LNK import preserves shortcut launch semantics with legacy setting "+legacySetting);
 Check(File.ReadAllBytes(lnk).SequenceEqual(saved),"import leaves shortcut contents unchanged");
}
var retained=ShortcutImportService.Create(lnk,true);
Check(ShortcutImportService.SameTarget(lnk,retained.Path),"original and stored shortcut deduplicate");
File.Delete(lnk);Check(File.Exists(retained.Path),"deleting original shortcut leaves managed LNK intact");
object inspectShell=Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell")!);object inspectLink=null;
try{dynamic sh=inspectShell;inspectLink=sh.CreateShortcut(retained.Path);dynamic li=inspectLink;Check((string)li.TargetPath==Environment.ProcessPath && (string)li.Arguments=="--shortcut-test" && (string)li.WorkingDirectory==root,"stored shortcut still resolves original target, arguments and working directory");}
finally{if(inspectLink!=null)System.Runtime.InteropServices.Marshal.FinalReleaseComObject(inspectLink);System.Runtime.InteropServices.Marshal.FinalReleaseComObject(inspectShell);}
var backupConfig=new LaunchPad.Models.LauncherConfig();backupConfig.GetOrCreateCategory("Links").Entries.Add(retained);
var point=BackupService.Create(backupConfig,"shortcut",true);File.Delete(retained.Path);
var restored=BackupService.Restore(point);var restoredItem=(LaunchPad.Models.AppItem)restored.Categories.SelectMany(c=>c.Entries).Single();
Check(File.Exists(restoredItem.Path) && File.ReadAllBytes(restoredItem.Path).SequenceEqual(saved),"backup restores shortcut bytes after managed copy is deleted");
Console.WriteLine("All Steam icon checks passed");
}catch(Exception e){Console.Error.WriteLine(e);Environment.ExitCode=1;}}
}
