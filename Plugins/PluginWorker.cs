using System.IO;
using System.Reflection;
using System.Runtime.Loader;

namespace LaunchPad.Plugins;
internal static class PluginWorker
{
    // The worker starts before WPF, single-instance routing, config, tray or hotkeys.
    [STAThread]
    public static int Main(string[] args)
    {
        if (args.Length > 0 && args[0] == "--configure-startup")
            return Services.StartupService.RunConfigurationHelper(args);
        if (args.Length == 2 && args[0] == "--plugin-worker")
        {
            try
            {
                var path = Path.GetFullPath(args[1]);
                var context = new WorkerContext(path);
                var assembly = context.LoadFromAssemblyPath(path);
                var entry = assembly.EntryPoint ?? throw new InvalidOperationException("Plugin has no entry point");
                var result = entry.Invoke(null, entry.GetParameters().Length == 0 ? null : new object[] { Array.Empty<string>() });
                if (result is Task task) { task.GetAwaiter().GetResult(); return task is Task<int> code ? code.Result : 0; }
                return result is int exitCode ? exitCode : 0;
            }
            catch (Exception ex) { Console.Error.WriteLine(ex.ToString()); return 1; }
        }
        var app = new App(); app.InitializeComponent(); return app.Run();
    }
    private sealed class WorkerContext : AssemblyLoadContext
    {
        private readonly AssemblyDependencyResolver _resolver;
        private readonly string _directory;
        public WorkerContext(string path) : base("PluginWorker") { _resolver = new(path); _directory = Path.GetDirectoryName(path)!; }
        protected override Assembly Load(AssemblyName name)
        {
            var path = _resolver.ResolveAssemblyToPath(name);
            if (path == null && !string.IsNullOrEmpty(name.Name) && name.Name.IndexOfAny(new[] { '/', '\\' }) < 0)
            {
                var local = Path.Combine(_directory, name.Name + ".dll");
                if (File.Exists(local)) path = local;
            }
            return path == null ? null : LoadFromAssemblyPath(path);
        }
        protected override IntPtr LoadUnmanagedDll(string name)
        {
            var path = _resolver.ResolveUnmanagedDllToPath(name);
            return path == null ? IntPtr.Zero : LoadUnmanagedDllFromPath(path);
        }
    }
}

