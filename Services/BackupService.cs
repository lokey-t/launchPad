using System.IO;
using System.IO.Compression;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using LaunchPad.Models;

namespace LaunchPad.Services;

public sealed class BackupPoint
{
    public string Id { get; set; } = Guid.NewGuid().ToString("N");
    public string Name { get; set; }
    public DateTime CreatedUtc { get; set; } = DateTime.UtcNow;
    public bool Saved { get; set; }
    public string Version { get; set; }
    public string Summary => $"{CreatedUtc.ToLocalTime():yyyy-MM-dd HH:mm:ss} · {(Saved ? AppLanguage.T("已保存") : AppLanguage.T("自动备份"))} · v{Version}";
}

/// <summary>Portable ZIP envelope; app versions do not gate configuration import.</summary>
public static class BackupService
{
    private static readonly object IoGate = new();
    private static readonly object QueueGate = new();
    private static Task _background = Task.CompletedTask;
    private static LauncherConfig _queued;
    private static bool _capturing;
    private static DateTime _nextExternalCheck;
    private static bool _configDirty = true;
    public static Task DrainAsync() { lock (QueueGate) return _background; }
    public static async void ScheduleAutomatic(LauncherConfig config)
    {
        if (Suspended || config == null || _capturing) return;
        if (!config.AutoBackup) { CheckAutomatic(config); return; }
        if (!_configDirty && DateTime.UtcNow < _nextExternalCheck) return;
        _capturing = true;
        _configDirty = false;
        try
        {
            await PluginPageStorage.CaptureAsync();
            _nextExternalCheck = DateTime.UtcNow.AddSeconds(30);
            if (Suspended) return;
            var copy = ConfigService.Deserialize(ConfigService.Serialize(config));
            lock (QueueGate)
            {
                _queued = copy;
                if (!_background.IsCompleted) return;
                _background = Task.Run(() =>
                {
                    while (true)
                    {
                        LauncherConfig next;
                        lock (QueueGate) { next = _queued; _queued = null; if (next == null) { _background = Task.CompletedTask; return; } }
                        if (!Suspended) CheckExternalChanges(next);
                    }
                });
            }
        }
        catch (Exception ex) { LastError = AppLanguage.T("自动备份失败：") + ex.Message; return; }
        finally { _capturing = false; }
    }
    public static void OnConfigSaved(LauncherConfig config)
    {
        _configDirty = true;
        if (System.Windows.Application.Current is App app && app.Config != null) ScheduleAutomatic(config);
        else CheckAutomatic(config);
    }
    private static string Root => Path.Combine(Path.GetDirectoryName(ConfigService.ConfigPath), "Backups");
    private static readonly JsonSerializerOptions Options = new() { WriteIndented = true, PropertyNameCaseInsensitive = true };
    private const long MaxExpandedSize = 512L * 1024 * 1024;
    public static string LastError { get; private set; }
    private static string _lastFingerprint;
    private static string _externalSignature;
    public static bool Suspended { get; set; }
    public static event Action Changed;
    private static string ArchivePath(BackupPoint point) => Path.Combine(Root, point.Id + ".qdtbackup");
    private static string InfoPath(BackupPoint point) => Path.Combine(Root, point.Id + ".json");

    public static List<BackupPoint> List()
    {
        lock (IoGate)
        {
            Directory.CreateDirectory(Root);
            var result = new List<BackupPoint>();
            foreach (var path in Directory.EnumerateFiles(Root, "*.json"))
            {
                try
                {
                    var point = JsonSerializer.Deserialize<BackupPoint>(File.ReadAllText(path), Options);
                    if (point != null && Guid.TryParseExact(point.Id, "N", out _) &&
                        Path.GetFileNameWithoutExtension(path) == point.Id && File.Exists(ArchivePath(point))) result.Add(point);
                }
                catch (JsonException) { /* An interrupted metadata write must not hide other points. */ }
            }
            return result.OrderByDescending(p => p.CreatedUtc).ToList();

        }
    }

    private static void WriteInfo(BackupPoint point)
    {
        var temp = InfoPath(point) + ".tmp";
        File.WriteAllText(temp, JsonSerializer.Serialize(point, Options));
        File.Move(temp, InfoPath(point), true);
    }

    public static void Update(BackupPoint point, string name, bool saved)
    {
        lock (IoGate)
        {
            point.Name = name;
            point.Saved = saved;
            WriteInfo(point);
            Changed?.Invoke();

        }
    }

    public static void Delete(BackupPoint point)
    {
        lock (IoGate)
        {
            File.Delete(ArchivePath(point));
            File.Delete(InfoPath(point));
            Changed?.Invoke();

        }
    }

    // Snapshot a referenced file's bytes, not just its path: replacing a background is a change too.
    private static (JsonObject Config, Dictionary<string, byte[]> Assets, Dictionary<string, byte[]> Plugins, string Fingerprint) Capture(LauncherConfig config)
    {
        var node = JsonNode.Parse(ConfigService.Serialize(config)).AsObject();
        var assets = new Dictionary<string, byte[]>();
        var capturedPaths = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        long assetBytes = 0;
        VisitAssets(node, (path) =>
        {
            if (string.IsNullOrWhiteSpace(path)) return path;
            if (capturedPaths.TryGetValue(path, out var captured)) return captured;
            // Missing source images already fall back to default appearance in the app.
            // Keep their path so a deleted file cannot prevent backing up the rest of the configuration.
            if (!File.Exists(path)) return path;
            var bytes = File.ReadAllBytes(path);
            var key = "assets/" + Convert.ToHexString(SHA256.HashData(bytes)) + Path.GetExtension(path).ToLowerInvariant();
            if (!assets.ContainsKey(key))
            {
                if (assetBytes + bytes.Length > MaxExpandedSize) throw new IOException("备份静态文件超过 512 MB。");
                assets.Add(key, bytes); assetBytes += bytes.Length;
            }
            return capturedPaths[path] = "qdtasset:" + key;
        });
        var fingerprint = Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(node.ToJsonString())));
        var plugins = PluginBackupStorage.Capture();
        return (node, assets, plugins, fingerprint + PluginBackupStorage.Fingerprint(plugins));
    }

    private static void VisitAssets(JsonNode node, Func<string, string> transform)
    {
        if (node is JsonObject obj)
            foreach (var pair in obj.ToList())
            {
                if ((pair.Key.Equals("CustomIconPath", StringComparison.OrdinalIgnoreCase) ||
                     pair.Key.Equals("BackgroundPath", StringComparison.OrdinalIgnoreCase) ||
                     pair.Key.Equals("Path", StringComparison.OrdinalIgnoreCase) && pair.Value is JsonValue shortcut &&
                         shortcut.TryGetValue<string>(out var shortcutPath) && shortcutPath.EndsWith(".lnk", StringComparison.OrdinalIgnoreCase) ||
                     pair.Value is JsonValue token && token.TryGetValue<string>(out var reference) && reference.StartsWith("qdtasset:", StringComparison.Ordinal)) && pair.Value is JsonValue value && value.TryGetValue<string>(out var path))
                    obj[pair.Key] = transform(path);
                else if (pair.Value != null) VisitAssets(pair.Value, transform);
            }
        else if (node is JsonArray array)
            foreach (var child in array) if (child != null) VisitAssets(child, transform);
    }

    public static BackupPoint Create(LauncherConfig config, string name, bool saved = true)
    {
        lock (IoGate)
        {
            var snapshot = Capture(config);
            return WriteSnapshot(snapshot.Config, snapshot.Assets, snapshot.Plugins, name, saved);

        }
    }

    private static BackupPoint WriteSnapshot(JsonObject config, Dictionary<string, byte[]> assets, Dictionary<string, byte[]> plugins, string name, bool saved)
    {
        lock (IoGate)
        {
            Directory.CreateDirectory(Root);
            var point = new BackupPoint { Name = name, Saved = saved,
                Version = typeof(BackupService).Assembly.GetName().Version?.ToString() ?? "unknown" };
            var temp = ArchivePath(point) + ".tmp";
            try
            {
                using (var archive = ZipFile.Open(temp, ZipArchiveMode.Create))
                {
                    using (var writer = new StreamWriter(archive.CreateEntry("manifest.json").Open()))
                        writer.Write(JsonSerializer.Serialize(new { Format = "LaunchPad.Backup", FormatVersion = 2, PluginSnapshotVersion = 1, point.Version, point.CreatedUtc }, Options));
                    using (var writer = new StreamWriter(archive.CreateEntry("config.json").Open())) writer.Write(config.ToJsonString(Options));
                    foreach (var plugin in plugins)
                    {
                        using var stream = archive.CreateEntry("plugins/" + plugin.Key, CompressionLevel.Optimal).Open();
                        stream.Write(plugin.Value);
                    }
                    foreach (var asset in assets)
                    {
                        using var stream = archive.CreateEntry(asset.Key, CompressionLevel.Optimal).Open();
                        stream.Write(asset.Value);
                    }
                }
                File.Move(temp, ArchivePath(point));
                WriteInfo(point);
            }
            finally { if (File.Exists(temp)) File.Delete(temp); }
            Changed?.Invoke();
            return point;

        }
    }

    public static void CheckAutomatic(LauncherConfig config)
    {
        lock (IoGate)
        {
            if (Suspended) return;
            if (!config.AutoBackup) { _lastFingerprint = null; return; }
            try
            {
                var snapshot = Capture(config);
                if (snapshot.Fingerprint == _lastFingerprint) { LastError = null; return; }
                if (_lastFingerprint == null && List().FirstOrDefault(p => !p.Saved) is BackupPoint latest)
                {
                    try
                    {
                        var previous = Read(ArchivePath(latest));
                        if (JsonNode.DeepEquals(previous.Config, snapshot.Config) && previous.Plugins != null && PluginBackupStorage.Fingerprint(previous.Plugins) == PluginBackupStorage.Fingerprint(snapshot.Plugins))
                        {
                            _lastFingerprint = snapshot.Fingerprint;
                            LastError = null;
                            return;
                        }
                    }
                    catch (InvalidDataException) { /* A damaged old point must not block new backups. */ }
                    catch (JsonException) { }
                }
                WriteSnapshot(snapshot.Config, snapshot.Assets, snapshot.Plugins, "自动备份", false);
                foreach (var old in List().Where(p => !p.Saved).Skip(30).ToList()) Delete(old);
                _lastFingerprint = snapshot.Fingerprint;
                LastError = null;
            }
            catch (Exception ex) { LastError = "自动备份失败：" + ex.Message; }
            Changed?.Invoke();

        }
    }

    public static void CheckExternalChanges(LauncherConfig config)
    {
        lock (IoGate)
        {
            if (Suspended) return;
            if (!config.AutoBackup) { _externalSignature = null; return; }
            try
            {
                var node = JsonNode.Parse(ConfigService.Serialize(config));
                var signature = new StringBuilder(node.ToJsonString());
                VisitAssets(node, path =>
                {
                    if (!string.IsNullOrWhiteSpace(path))
                    {
                        var file = new FileInfo(path);
                        signature.Append(path).Append(file.Exists ? file.LastWriteTimeUtc.Ticks : 0).Append(file.Exists ? file.Length : 0);
                    }
                    return path;
                });
                signature.Append(PluginBackupStorage.Signature());
                var value = signature.ToString();
                if (_externalSignature == value) return;
                CheckAutomatic(config);
                if (LastError == null) _externalSignature = value;
            }
            catch (Exception ex) { LastError = "自动备份失败：" + ex.Message; }

        }
    }

    public static void Export(BackupPoint point, string destination) => File.Copy(ArchivePath(point), destination, true);

    private static (JsonObject Config, Dictionary<string, byte[]> Assets, Dictionary<string, byte[]> Plugins) Read(string path)
    {
        using var archive = ZipFile.OpenRead(path);
        if (archive.Entries.Count > 60000 || archive.Entries.Sum(e => e.Length) > MaxExpandedSize * 2)
            throw new InvalidDataException("备份内容过大。");
        if (archive.Entries.Select(e => e.FullName).Distinct(StringComparer.OrdinalIgnoreCase).Count() != archive.Entries.Count)
            throw new InvalidDataException("备份包含重复文件。");
        var entry = archive.GetEntry("config.json") ?? throw new InvalidDataException("备份缺少 config.json。");
        using var reader = new StreamReader(entry.Open());
        var config = JsonNode.Parse(reader.ReadToEnd()) as JsonObject ?? throw new InvalidDataException("配置格式无效。");
        ConfigService.Deserialize(config.ToJsonString()); // Validate before adding a point or changing live data.
        var assets = new Dictionary<string, byte[]>();
        foreach (var asset in archive.Entries.Where(e => e.FullName.StartsWith("assets/", StringComparison.Ordinal)))
        {
            var filename = asset.FullName[7..];
            if (filename.Length == 0 || filename.IndexOfAny(new[] { '/', '\\', ':' }) >= 0 || filename.Contains("..") || filename.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0)
                throw new InvalidDataException("备份静态文件路径无效。");
            using var stream = asset.Open();
            using var buffer = new MemoryStream();
            stream.CopyTo(buffer);
            assets.Add(asset.FullName, buffer.ToArray());
        }
        VisitAssets(config, value =>
        {
            if (value?.StartsWith("qdtasset:", StringComparison.Ordinal) == true && !assets.ContainsKey(value[9..]))
                throw new InvalidDataException("备份缺少引用的静态文件。");
            return value;
        });
        Dictionary<string, byte[]> plugins = null;
        var metadata = archive.GetEntry("manifest.json");
        if (metadata != null)
        {
            if (metadata.Length > 65536) throw new InvalidDataException("Oversized backup manifest.");
            using var info = new StreamReader(metadata.Open());
            var manifest = JsonNode.Parse(info.ReadToEnd());
            if (manifest?["PluginSnapshotVersion"] != null)
            {
                if (manifest["PluginSnapshotVersion"].GetValue<int>() != 1)
                    throw new InvalidDataException("This plugin snapshot requires a newer LaunchPad version.");
                plugins = new();
            }
        }
        foreach (var plugin in archive.Entries.Where(e => e.FullName.StartsWith("plugins/", StringComparison.Ordinal)))
        {
            if (plugins == null) throw new InvalidDataException("Missing plugin snapshot version.");
            var relative = PluginBackupStorage.SafeRelative(plugin.FullName[8..]);
            if (((plugin.ExternalAttributes >> 16) & 0xF000) == 0xA000) throw new InvalidDataException("Linked plugin archive entry.");
            using var input = plugin.Open(); using var output = new MemoryStream(); input.CopyTo(output);
            plugins.Add(relative, output.ToArray());
        }
        return (config, assets, plugins);
    }

    public static BackupPoint Import(string path)
    {
        lock (IoGate)
        {
            Read(path);
            // Preserve the original envelope too, including future metadata and resources.
            var point = new BackupPoint { Name = Path.GetFileNameWithoutExtension(path), Saved = true, Version = "unknown" };
            using (var archive = ZipFile.OpenRead(path))
            {
                if (archive.GetEntry("manifest.json") is ZipArchiveEntry manifest)
                {
                    using var reader = new StreamReader(manifest.Open());
                    var info = JsonNode.Parse(reader.ReadToEnd());
                    point.Version = info?["Version"]?.ToString() ?? "unknown";
                }
            }
            Directory.CreateDirectory(Root);
            File.Copy(path, ArchivePath(point));
            WriteInfo(point);
            Changed?.Invoke();
            return point;

        }
    }

    public static LauncherConfig Restore(BackupPoint point)
    {
        lock (IoGate)
        {
            var data = Read(ArchivePath(point));
            var assetRoot = Path.Combine(Path.GetDirectoryName(ConfigService.ConfigPath), "RestoredAssets", Guid.NewGuid().ToString("N"));
            Directory.CreateDirectory(assetRoot);
            foreach (var asset in data.Assets) File.WriteAllBytes(Path.Combine(assetRoot, asset.Key[7..]), asset.Value);
            VisitAssets(data.Config, value => value?.StartsWith("qdtasset:", StringComparison.Ordinal) == true
                ? Path.Combine(assetRoot, value[9..][7..]) : value);
            return ConfigService.Deserialize(data.Config.ToJsonString());

        }
    }
    public static bool IncludesPlugins(BackupPoint point) => Read(ArchivePath(point)).Plugins != null;
    public static LauncherConfig RestoreAll(BackupPoint point, Action<LauncherConfig> commit)
    {
        lock (IoGate)
        {
            var plugins = Read(ArchivePath(point)).Plugins;
            var config = Restore(point);
            if (plugins == null) commit(config); // Old backups never erase plugins they did not contain.
            else PluginBackupStorage.Replace(plugins, () => commit(config));
            _lastFingerprint = _externalSignature = null;
            return config;

        }
    }

}
