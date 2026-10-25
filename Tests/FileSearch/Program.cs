using LaunchPad.Services;
System.Diagnostics.Trace.Listeners.Add(new System.Diagnostics.TextWriterTraceListener(Console.Out));
System.Diagnostics.Trace.AutoFlush=true;
static void Check(bool ok,string message){if(!ok)throw new Exception(message);Console.WriteLine("PASS "+message);}
static async Task Until(Func<Task<bool>> condition){for(int i=0;i<100;i++){if(await condition())return;await Task.Delay(100);}throw new Exception("Timed out");}
var root=Path.Combine(Path.GetTempPath(),"LaunchPad-SearchTest-"+Guid.NewGuid().ToString("N"));var disk=Path.Combine(root,"disk");var cache=Path.Combine(root,"cache");Directory.CreateDirectory(disk);
File.WriteAllText(Path.Combine(disk,"报告.txt"),"abc");File.WriteAllText(Path.Combine(disk,"report.txt"),"abc");File.WriteAllText(Path.Combine(disk,"prefix-report.txt"),"abcd");
var folder=Path.Combine(disk,"nested");Directory.CreateDirectory(folder);File.WriteAllText(Path.Combine(folder,"notes.md"),"text");
using var index=new FileSearchIndex(cache,()=>new[]{disk});index.Start();
try { await Until(()=>Task.FromResult(!index.IsIndexing&&File.Exists(Path.Combine(cache,"files.bin")))); }
catch { Console.WriteLine($"Index diagnostics: files={index.Count}, indexing={index.IsIndexing}, failed={index.Failed}, version={index.Version}, cacheUnavailable={index.CacheUnavailable}, skipped={index.SkippedDirectories}, root={root}"); throw; }
var result=await index.SearchAsync("report.txt",1,CancellationToken.None);Check(result.Total==2&&result.Files.Single().Name=="report.txt","exact filename ranks first; result count remains accurate when capped");
index.SetPreferredPaths(new[]{Path.Combine(disk,"prefix-report.txt")});
Check((await index.SearchAsync("report.txt",1,CancellationToken.None)).Files.Single().Name=="prefix-report.txt","added file outranks other matches");
Check(index.Priority(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows),"System32","test.dll"))>index.Priority("D:\\UserProjects\\test.txt"),"system paths rank below ordinary user files");
index.SetPreferredPaths(Array.Empty<string>());
Check(AppSearchMatcher.Score("Visual Studio Code","","vsc")<int.MaxValue,"application abbreviations match ordered characters");
Check(AppSearchMatcher.Score("项目管理工具","","项目工具")<int.MaxValue,"Chinese names support omitted characters");
Check(AppSearchMatcher.Score("Chrome","","Chome")<int.MaxValue,"minor spelling errors match apps");
Check(AppSearchMatcher.Score("Chrome","","Excel")==int.MaxValue,"unrelated application names do not match");
Check((await index.SearchAsync("nested notes",100,CancellationToken.None)).Files.Single().Name=="notes.md","multiple keywords match paths");
Check((await index.SearchAsync("报告",100,CancellationToken.None)).Files.Single().Length==3,"Unicode names and metadata are indexed");
using(var cancel=new CancellationTokenSource()){cancel.Cancel();try{await index.SearchAsync("report",100,cancel.Token);throw new Exception("Cancellation missing");}catch(OperationCanceledException){Console.WriteLine("PASS cancellation");}}
var created=Path.Combine(disk,"new.txt");File.WriteAllText(created,"new");await Until(async()=>(await index.SearchAsync("new.txt",100,CancellationToken.None)).Total==1);Console.WriteLine("PASS created files appear without rescanning the entire drive");
Directory.Move(folder,Path.Combine(disk,"renamed"));await Until(async()=>(await index.SearchAsync("renamed notes",100,CancellationToken.None)).Total==1&&(await index.SearchAsync("nested notes",100,CancellationToken.None)).Total==0);Console.WriteLine("PASS directory rename updates descendant paths");
File.Delete(created);await Until(async()=>(await index.SearchAsync("new.txt",100,CancellationToken.None)).Total==0);Console.WriteLine("PASS deletion removes stale result");
var saved=File.GetLastWriteTimeUtc(Path.Combine(cache,"files.bin"));index.Rebuild();await Until(()=>Task.FromResult(File.GetLastWriteTimeUtc(Path.Combine(cache,"files.bin"))>saved));
index.Dispose();await index.Completion.WaitAsync(TimeSpan.FromSeconds(5));
using var restored=new FileSearchIndex(cache,()=>new[]{disk});restored.Start();await Until(async()=>(await restored.SearchAsync("report.txt",100,CancellationToken.None)).Total==2);
Check(!restored.Failed,"saved index remains readable after restart");restored.Dispose();await restored.Completion.WaitAsync(TimeSpan.FromSeconds(5));
Console.WriteLine("PASS index worker exits cleanly");
// Benchmark cached search independently of disk traversal.
var perfCache=Path.Combine(root,"perf-cache");Directory.CreateDirectory(perfCache);
using(var writer=new BinaryWriter(File.Create(Path.Combine(perfCache,"files.bin")))){writer.Write(1);for(int i=0;i<100000;i++){writer.Write(Path.Combine(disk,$"indexed-report-{i:D6}.txt"));writer.Write(false);writer.Write(DateTime.UtcNow.Ticks);writer.Write(100L);}}
using var rootGate=new ManualResetEventSlim(false);using var loaded=new ManualResetEventSlim(false);
using var large=new FileSearchIndex(perfCache,()=>{loaded.Set();rootGate.Wait();return new[]{disk};});large.Start();
Check(loaded.Wait(TimeSpan.FromSeconds(10)),"100,000 cached entries load successfully");
try
{
    var timer=System.Diagnostics.Stopwatch.StartNew();
    var matches=await large.SearchAsync("indexed-report",100,CancellationToken.None);
    timer.Stop();
    Check(matches.Total==100000&&matches.Files.Count==100,"large result set stays capped without losing match count");
    Console.WriteLine($"Cached search 100,000 entries: {timer.ElapsedMilliseconds} ms");
    Check((await large.SearchAsync("indexed-report-000",100,CancellationToken.None)).Total==1000,"narrow query produces reusable candidates");
    timer.Restart();
    Check((await large.SearchAsync("indexed-report-0000",100,CancellationToken.None)).Total==100 && large.LastQueryVisited==1000,"refining query visits only previous 1,000 candidates");
    Console.WriteLine($"Refined search: {large.LastQueryVisited} entries, {timer.ElapsedMilliseconds} ms");
    Check((await large.SearchAsync("indexed-report-000",100,CancellationToken.None)).Total==1000&&large.LastQueryVisited==100000,"backspacing searches full index and preserves results");
}
finally{large.Dispose();rootGate.Set();await large.Completion.WaitAsync(TimeSpan.FromSeconds(5));}
