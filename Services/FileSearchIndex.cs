using System.Collections.Concurrent;
using System.IO;

namespace LaunchPad.Services;

public sealed record IndexedFile(string Path, bool IsDirectory, long ModifiedTicks, long Length)
{
    private string _name;
    public string Name => _name ??= System.IO.Path.GetFileName(Path.TrimEnd('\\', '/'));
    internal sealed record RankedLocation(int Version, int Value);
    internal RankedLocation CachedPriority;
    public bool Equals(IndexedFile other) => other != null && Path == other.Path && IsDirectory == other.IsDirectory && ModifiedTicks == other.ModifiedTicks && Length == other.Length;
    public override int GetHashCode() => HashCode.Combine(Path, IsDirectory, ModifiedTicks, Length);
}
public sealed record FileSearchResults(IReadOnlyList<IndexedFile> Files, int Total);

/// <summary>Local filename index. One background worker owns scans, watchers and cache writes.</summary>
public sealed class FileSearchIndex : IDisposable
{
    private static readonly Lazy<FileSearchIndex> Shared = new(() => new FileSearchIndex(
        System.IO.Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "LaunchPad", "SearchIndex")));
    public static FileSearchIndex Current => Shared.Value;
    public static void StopIfStarted() { if (Shared.IsValueCreated) Shared.Value.Dispose(); }
    private readonly ConcurrentDictionary<string, IndexedFile> _files = new(StringComparer.OrdinalIgnoreCase);
    private readonly ConcurrentDictionary<string, byte> _changes = new(StringComparer.OrdinalIgnoreCase);
    private readonly string _cacheDirectory;
    private readonly Func<IEnumerable<string>> _roots;
    private readonly CancellationTokenSource _stop = new();
    private readonly List<FileSystemWatcher> _watchers = new();
    private int _started, _rebuild = 1, _skipped;
    private long _version;
    private volatile bool _indexing;
    private volatile string[] _preferred = Array.Empty<string>();
    private int _priorityVersion;
    private readonly object _queryGate = new();
    private string _previousQuery;
    private long _previousVersion = -1;
    private IndexedFile[] _previousMatches;
    internal int LastQueryVisited { get; private set; }
    private volatile bool _active = true;
    private int _backgroundEntries;
    public void SetActive(bool active) => _active = active;
    private static readonly string[] UserFolders = new[] {
        Environment.GetFolderPath(Environment.SpecialFolder.DesktopDirectory),
        Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments),
        Environment.GetFolderPath(Environment.SpecialFolder.MyPictures),
        Environment.GetFolderPath(Environment.SpecialFolder.MyMusic),
        Environment.GetFolderPath(Environment.SpecialFolder.MyVideos),
        System.IO.Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile),"Downloads")
    }.Where(p=>!string.IsNullOrWhiteSpace(p)).ToArray();
    private static readonly string[] SystemFolders = new[] {
        Environment.GetFolderPath(Environment.SpecialFolder.Windows),
        Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),
        Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86),
        Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData),
        Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
        Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData)
    }.Where(p=>!string.IsNullOrWhiteSpace(p)).ToArray();
    private static bool Within(string path,string directory) => path.Equals(directory,StringComparison.OrdinalIgnoreCase) ||
        path.StartsWith(directory.TrimEnd('\\','/')+System.IO.Path.DirectorySeparatorChar,StringComparison.OrdinalIgnoreCase);
    public void SetPreferredPaths(IEnumerable<string> paths)
    {
        var next=paths.Where(p=>!string.IsNullOrWhiteSpace(p)&&System.IO.Path.IsPathFullyQualified(p))
            .Select(p=>System.IO.Path.GetFullPath(p).TrimEnd('\\','/')).Where(p=>p.Length>2)
            .Distinct(StringComparer.OrdinalIgnoreCase).Order(StringComparer.OrdinalIgnoreCase).ToArray();
        if(next.SequenceEqual(_preferred,StringComparer.OrdinalIgnoreCase))return;
        _preferred=next;Interlocked.Increment(ref _priorityVersion);Interlocked.Increment(ref _version);
        foreach (var path in next) if (!_files.ContainsKey(path)) _changes.TryAdd(path,1);
    }
    public int Priority(string path)
    {
        if(_preferred.Any(p=>Within(path,p)))return 0;
        if(SystemFolders.Any(p=>Within(path,p)) || path.Split('\\','/').Any(p=>p.Equals("$Recycle.Bin",StringComparison.OrdinalIgnoreCase)||p.Equals("System Volume Information",StringComparison.OrdinalIgnoreCase)||p.Equals("AppData",StringComparison.OrdinalIgnoreCase)))return 3;
        if(UserFolders.Any(p=>Within(path,p)))return 1;
        return 2;
    }
    private readonly TaskCompletionSource _completion = new(TaskCreationOptions.RunContinuationsAsynchronously);
    public Task Completion => _completion.Task;
    public bool Failed { get; private set; }
    public int Count => _files.Count;
    public long Version => Interlocked.Read(ref _version);
    public bool IsIndexing => _indexing;
    public int SkippedDirectories => Volatile.Read(ref _skipped);
    public bool CacheUnavailable { get; private set; }
    public FileSearchIndex(string cacheDirectory, Func<IEnumerable<string>> roots = null)
    {
        _cacheDirectory = System.IO.Path.GetFullPath(cacheDirectory);
        _roots = roots ?? LocalRoots;
    }
    private static IEnumerable<string> LocalRoots()
    {
        var roots = new List<string>();
        foreach (var drive in DriveInfo.GetDrives())
            try { if (drive.IsReady && drive.DriveType is DriveType.Fixed or DriveType.Removable) roots.Add(drive.RootDirectory.FullName); }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
        return roots;
    }
    public void Start()
    {
        if (Interlocked.Exchange(ref _started, 1) != 0) return;
        _indexing = true;
        new Thread(Work) { IsBackground = true, Name = "LaunchPad file index", Priority = ThreadPriority.BelowNormal }.Start();
    }
    public void Rebuild() => Interlocked.Exchange(ref _rebuild, 1);
    public static bool Matches(string name, string path, string query)
    {
        var tokens = query.Split(' ', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
        return tokens.Length > 0 && tokens.All(t => (name ?? "").Contains(t, StringComparison.OrdinalIgnoreCase) ||
            (path ?? "").Contains(t, StringComparison.OrdinalIgnoreCase));
    }
    public Task<FileSearchResults> SearchAsync(string query, int limit, CancellationToken cancellation)
    {
        return Task.Run(() =>
        {
            var tokens = query.Trim().Split(' ', StringSplitOptions.RemoveEmptyEntries);
            if (tokens.Length == 0) return new FileSearchResults(Array.Empty<IndexedFile>(), 0);
            limit = Math.Clamp(limit, 1, 500);
            int Rank(string name) => name.Equals(query, StringComparison.OrdinalIgnoreCase) ? 0 :
                name.StartsWith(query, StringComparison.OrdinalIgnoreCase) ? 1 :
                tokens.All(t => name.Contains(t, StringComparison.OrdinalIgnoreCase)) ? 2 : 3;
            var comparer = Comparer<(int Rank, string Name, IndexedFile File)>.Create((a, b) =>
            {
                int comparison = a.Rank.CompareTo(b.Rank);
                if (comparison == 0) comparison = StringComparer.OrdinalIgnoreCase.Compare(a.Name, b.Name);
                return comparison != 0 ? comparison : StringComparer.OrdinalIgnoreCase.Compare(a.File.Path, b.File.Path);
            });
            var best = new SortedSet<(int Rank, string Name, IndexedFile File)>(comparer);
            long version = Version;
            int priorityVersion = Volatile.Read(ref _priorityVersion);
            IEnumerable<IndexedFile> source = _files.Select(p => p.Value);
            lock (_queryGate)
                if (_previousMatches != null && _previousVersion == version &&
                    query.Contains(_previousQuery, StringComparison.OrdinalIgnoreCase)) source = _previousMatches;
            List<IndexedFile> matches = new();
            int total = 0, visited = 0;
            foreach (var f in source)
            {
                if ((visited++ & 127) == 0) cancellation.ThrowIfCancellationRequested();
                if (!tokens.All(t => f.Path.Contains(t, StringComparison.OrdinalIgnoreCase))) continue;
                total++;
                if (matches != null)
                {
                    if (matches.Count < 50000) matches.Add(f); else matches = null;
                }
                string name=f.Name;
                var priority = Volatile.Read(ref f.CachedPriority);
                if (priority?.Version != priorityVersion)
                {
                    priority = new IndexedFile.RankedLocation(priorityVersion, Priority(f.Path));
                    Volatile.Write(ref f.CachedPriority, priority);
                }
                var candidate=(priority.Value*10+Rank(name),name,f);
                if (best.Count==limit && comparer.Compare(candidate,best.Max)>=0) continue;
                best.Add(candidate);
                if (best.Count > limit) best.Remove(best.Max);
            }
            cancellation.ThrowIfCancellationRequested();
            LastQueryVisited = visited;
            if (Version == version)
                lock (_queryGate) { _previousQuery=query; _previousVersion=version; _previousMatches=matches?.ToArray(); }
            return new FileSearchResults(best.Select(item=>item.File).ToArray(), total);
        }, cancellation);
    }
    private void Work()
    {
        try
        {
            Load();
            DateTime lastSave = DateTime.UtcNow, lastRoots = DateTime.MinValue;
            long savedVersion = -1;
            string[] roots = Array.Empty<string>();
            while (!_stop.IsCancellationRequested)
            {
                if (DateTime.UtcNow - lastRoots > TimeSpan.FromSeconds(30))
                {
                    var next = _roots().Select(System.IO.Path.GetFullPath).Distinct(StringComparer.OrdinalIgnoreCase).Order().ToArray();
                    if (!next.SequenceEqual(roots, StringComparer.OrdinalIgnoreCase))
                    {
                        roots = next;
                        foreach (var watcher in _watchers) watcher.Dispose();
                        _watchers.Clear();
                        foreach (var root in roots) Watch(root);
                        Rebuild();
                    }
                    lastRoots = DateTime.UtcNow;
                }
                if (Interlocked.Exchange(ref _rebuild, 0) == 1)
                {
                    _indexing = true; _skipped = 0; Interlocked.Increment(ref _version);
                    // Keep cached results searchable while the fresh index is collected.
                    var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
                    var pending=new PriorityQueue<string,int>();
                    foreach(var path in _preferred)
                    {
                        if(!roots.Any(root=>Within(path,root)))continue;
                        try
                        {
                            if(Directory.Exists(path)) pending.Enqueue(path,0);
                            else if(File.Exists(path)) { var info=new FileInfo(path);_files[path]=new IndexedFile(path,false,info.LastWriteTimeUtc.Ticks,info.Length);seen.Add(path); }
                        }
                        catch(Exception ex) when(ex is IOException or UnauthorizedAccessException) { }
                    }
                    foreach(var path in UserFolders)
                        if(roots.Any(root=>Within(path,root)) && Directory.Exists(path))pending.Enqueue(path,Priority(path));
                    foreach(var root in roots)pending.Enqueue(root,Priority(root));
                    ScanPending(pending,seen);
                    foreach (var key in _files.Keys)
                        if (!seen.Contains(key)) _files.TryRemove(key, out _);
                    ApplyChanges();
                    _indexing = false; Interlocked.Increment(ref _version);
                    Save(); lastSave = DateTime.UtcNow; savedVersion = Version;
                }
                ApplyChanges();
                if (Version != savedVersion && DateTime.UtcNow - lastSave > TimeSpan.FromMinutes(1))
                { Save(); lastSave = DateTime.UtcNow; savedVersion = Version; }
                if (_stop.Token.WaitHandle.WaitOne(500)) break;
            }
        }
        catch (OperationCanceledException) { }
        catch (Exception ex) { Failed = true; System.Diagnostics.Trace.WriteLine("File search index: " + ex); }
        finally
        {
            foreach (var watcher in _watchers) watcher.Dispose();
            _indexing = false; Interlocked.Increment(ref _version);
            _completion.TrySetResult();
        }
    }
    private bool Excluded(string path) => path.Equals(_cacheDirectory, StringComparison.OrdinalIgnoreCase) ||
        path.StartsWith(_cacheDirectory + System.IO.Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase);
    private void Scan(string root, HashSet<string> seen = null)
    {
        var pending = new PriorityQueue<string,int>();pending.Enqueue(root,Priority(root));
        ScanPending(pending,seen);
    }
    private void ScanPending(PriorityQueue<string,int> pending,HashSet<string> seen)
    {
        var visited=new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var options = new EnumerationOptions { RecurseSubdirectories = false, IgnoreInaccessible = false, AttributesToSkip = 0 };
        while (pending.Count > 0)
        {
            _stop.Token.ThrowIfCancellationRequested();
            var directory = pending.Dequeue();
            if (Excluded(directory) || !visited.Add(directory)) continue;
            try
            {
                if((new DirectoryInfo(directory).Attributes & FileAttributes.ReparsePoint)!=0)continue;
                foreach (var info in new DirectoryInfo(directory).EnumerateFileSystemInfos("*", options))
                {
                    _stop.Token.ThrowIfCancellationRequested();
                    if (Excluded(info.FullName)) continue;
                    if (!_active && (++_backgroundEntries & 511) == 0 && _stop.Token.WaitHandle.WaitOne(10))
                        _stop.Token.ThrowIfCancellationRequested();
                    try
                    {
                        var attributes = info.Attributes;
                        bool folder = (attributes & FileAttributes.Directory) != 0;
                        _files[info.FullName] = new IndexedFile(info.FullName, folder, info.LastWriteTimeUtc.Ticks,
                            info is FileInfo file ? file.Length : 0);
                        seen?.Add(info.FullName);
                        if (folder && (attributes & FileAttributes.ReparsePoint) == 0) pending.Enqueue(info.FullName,Priority(info.FullName));
                    }
                    catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
                }
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { Interlocked.Increment(ref _skipped); }
            Interlocked.Increment(ref _version);
        }
    }
    private void Watch(string root)
    {
        FileSystemWatcher watcher = null;
        try
        {
            watcher = new FileSystemWatcher(root) { IncludeSubdirectories = true, InternalBufferSize = 65536,
                NotifyFilter = NotifyFilters.FileName | NotifyFilters.DirectoryName | NotifyFilters.LastWrite | NotifyFilters.Size };
            void Change(string path, byte recursive = 0)
            {
                if (Excluded(path)) return;
                if (_changes.Count > 10000) { _changes.Clear(); Rebuild(); }
                else _changes.AddOrUpdate(path,recursive,(_,old)=>(byte)Math.Max(old,recursive));
            }
            watcher.Created += (_, e) => Change(e.FullPath,1);
            watcher.Changed += (_, e) => Change(e.FullPath);
            watcher.Deleted += (_, e) => Change(e.FullPath);
            watcher.Renamed += (_, e) => { Change(e.OldFullPath); Change(e.FullPath,1); };
            watcher.Error += (_, _) => Rebuild();
            watcher.EnableRaisingEvents = true; _watchers.Add(watcher);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or ArgumentException)
        { watcher?.Dispose(); Interlocked.Increment(ref _skipped); }
    }
    private void ApplyChanges()
    {
        foreach (var path in _changes.Keys.OrderBy(Priority))
        {
            _stop.Token.ThrowIfCancellationRequested();
            if (!_changes.TryRemove(path, out var recursive)) continue;
            try
            {
                if (Directory.Exists(path))
                {
                    var info = new DirectoryInfo(path);
                    _files[path] = new IndexedFile(path, true, info.LastWriteTimeUtc.Ticks, 0);
                    if (recursive==1 && (info.Attributes & FileAttributes.ReparsePoint) == 0) Scan(path);
                }
                else if (File.Exists(path))
                {
                    var info = new FileInfo(path);
                    _files[path] = new IndexedFile(path, false, info.LastWriteTimeUtc.Ticks, info.Length);
                }
                else
                {
                    bool wasDirectory = _files.TryRemove(path, out var removed) && removed.IsDirectory;
                    if (wasDirectory)
                        foreach (var key in _files.Keys)
                            if (key.StartsWith(path + System.IO.Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase)) _files.TryRemove(key, out _);
                }
            }
            catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
            Interlocked.Increment(ref _version);
        }
    }
    private void Load()
    {
        try
        {
            using var reader = new BinaryReader(File.OpenRead(System.IO.Path.Combine(_cacheDirectory, "files.bin")));
            if (reader.ReadInt32() != 1) return;
            while (reader.BaseStream.Position < reader.BaseStream.Length)
            {
                _stop.Token.ThrowIfCancellationRequested();
                var record = new IndexedFile(reader.ReadString(), reader.ReadBoolean(), reader.ReadInt64(), reader.ReadInt64());
                if (!System.IO.Path.IsPathFullyQualified(record.Path) || record.ModifiedTicks < 0 || record.ModifiedTicks > DateTime.MaxValue.Ticks) throw new InvalidDataException();
                _files[record.Path] = record;
            }
            Interlocked.Increment(ref _version);
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException or ArgumentException) { _files.Clear(); }
    }
    private void Save()
    {
        try
        {
            Directory.CreateDirectory(_cacheDirectory);
            string temporary = System.IO.Path.Combine(_cacheDirectory, "files.tmp");
            using (var writer = new BinaryWriter(File.Create(temporary)))
            {
                writer.Write(1);
                foreach (var record in _files.Values)
                {
                    _stop.Token.ThrowIfCancellationRequested();
                    writer.Write(record.Path); writer.Write(record.IsDirectory); writer.Write(record.ModifiedTicks); writer.Write(record.Length);
                }
            }
            File.Move(temporary, System.IO.Path.Combine(_cacheDirectory, "files.bin"), true);
            CacheUnavailable = false;
        }
        catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { CacheUnavailable = true; System.Diagnostics.Trace.WriteLine("File index cache: " + ex); }
    }
    public void Dispose() => _stop.Cancel();
}
