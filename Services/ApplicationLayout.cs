using System.IO;
namespace LaunchPad.Services;

/// <summary>Resolves both the original flat deployment and the organized publish layout.</summary>
public static class ApplicationLayout
{
    public static string InstallDirectory
    {
        get
        {
            var directory = Path.GetDirectoryName(typeof(ApplicationLayout).Assembly.Location)!;
            if (Path.GetFileName(directory).Equals("runtime", StringComparison.OrdinalIgnoreCase))
            {
                var parent = Path.GetDirectoryName(directory)!;
                if (File.Exists(Path.Combine(parent, "LaunchPad.exe"))) return parent;
            }
            return directory;
        }
    }
    public static string AssemblyPath(string root) => File.Exists(Path.Combine(root, "runtime", "LaunchPad.dll"))
        ? "runtime/LaunchPad.dll" : "LaunchPad.dll";
}
