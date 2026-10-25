using System.IO;
using Microsoft.Win32;

namespace LaunchPad.Services;

public static class ExplorerIntegration
{
    public const string AddArgument = "--add-to-launchpad";
    public static string GetImportPath(string[] args) =>
        args.Length == 2 && args[0] == AddArgument && Path.IsPathFullyQualified(args[1]) ? args[1] : null;

    public static void Register()
    {
        var exe=Environment.ProcessPath;
        if (string.IsNullOrEmpty(exe) || !Path.GetFileName(exe).Equals("LaunchPad.exe",StringComparison.OrdinalIgnoreCase)) return;
        foreach(var type in new[]{"*", "Directory", "Drive"})
        {
            using var key=Registry.CurrentUser.CreateSubKey($@"Software\Classes\{type}\shell\LaunchPad.Add");
            key.SetValue("",AppLanguage.T("添加到 LaunchPad"));
            key.SetValue("Icon",$"\"{exe}\",0");
            key.SetValue("MultiSelectModel","Single");
            using var command=key.CreateSubKey("command");
            command.SetValue("",$"\"{exe}\" {AddArgument} \"%1\"");
        }
    }
}
