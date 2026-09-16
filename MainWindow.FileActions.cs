using System.Diagnostics;
using System.IO;
using System.Windows.Controls;
using LaunchPad.Models;
using LaunchPad.Services;
using Microsoft.VisualBasic.FileIO;

namespace LaunchPad;
public partial class MainWindow
{
    private MenuItem FileAction(string label, Action action, bool enabled)
    {
        var menu = new MenuItem { Header = AppLanguage.T(label), IsEnabled = enabled };
        menu.Click += (_, e) =>
        {
            e.Handled = true;
            try { WithFeatureDialog(() => { action(); return true; }); }
            catch (Exception ex) { WithFeatureDialog(() => { PromptDialog.Notify(this, AppLanguage.T("文件操作失败"), ex.Message); return true; }); }
        };
        return menu;
    }

    private static bool HasLocalFile(AppItem item) => !string.IsNullOrWhiteSpace(item.Path)
        && Path.IsPathFullyQualified(item.Path) && (File.Exists(item.Path) || Directory.Exists(item.Path));

    private void AddFileActions(ItemCollection menu, AppItem item)
    {
        bool available = HasLocalFile(item);
        menu.Add(FileAction("打开文件所在位置", () =>
        {
            if (!HasLocalFile(item)) throw new FileNotFoundException(AppLanguage.T("文件已不存在。"));
            var start = new ProcessStartInfo("explorer.exe") { UseShellExecute = true };
            start.Arguments = "/select,\"" + Path.GetFullPath(item.Path) + "\"";
            Process.Start(start)?.Dispose();
        }, available));
        var management = new MenuItem { Header = AppLanguage.T("文件管理") };
        management.Items.Add(FileAction("在终端中打开", () =>
        {
            if (!HasLocalFile(item)) throw new FileNotFoundException(AppLanguage.T("文件已不存在。"));
            var directory = Directory.Exists(item.Path) ? Path.GetFullPath(item.Path) : Path.GetDirectoryName(Path.GetFullPath(item.Path));
            var start = new ProcessStartInfo(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.System), "WindowsPowerShell", "v1.0", "powershell.exe"))
            {
                UseShellExecute = true, WorkingDirectory = directory
            };
            Process.Start(start)?.Dispose();
        }, available));
        management.Items.Add(FileAction("属性", () =>
        {
            if (!HasLocalFile(item)) throw new FileNotFoundException(AppLanguage.T("文件已不存在。"));
            FilePropertiesService.Show(Path.GetFullPath(item.Path), new System.Windows.Interop.WindowInteropHelper(this).Handle);
        }, available));
        management.Items.Add(FileAction("删除文件…", () =>
        {
            if (!HasLocalFile(item)) throw new FileNotFoundException(AppLanguage.T("文件已不存在。"));
            string path = Path.GetFullPath(item.Path);
            if (string.Equals(Path.GetPathRoot(path)?.TrimEnd('\\'), path.TrimEnd('\\'), StringComparison.OrdinalIgnoreCase))
                throw new IOException(AppLanguage.T("不能删除磁盘根目录。"));
            if (!PromptDialog.Confirm(this, AppLanguage.T("删除文件"),
                AppLanguage.T("将以下文件或文件夹移入回收站？这会删除磁盘上的实际内容，不只是启动台条目。") + "\n\n" + path)) return;
            if (Directory.Exists(path)) FileSystem.DeleteDirectory(path, UIOption.OnlyErrorDialogs, RecycleOption.SendToRecycleBin, UICancelOption.ThrowException);
            else FileSystem.DeleteFile(path, UIOption.OnlyErrorDialogs, RecycleOption.SendToRecycleBin, UICancelOption.ThrowException);
            if (!File.Exists(path) && !Directory.Exists(path)) RemoveEntry(item);
        }, available));
        menu.Add(management);
    }

    private void AddEntryFileActions(ContextMenu menu, AppEntry entry)
    {
        if (entry is AppItem item) AddFileActions(menu.Items, item);
        else if (entry is AppFolder folder)
        {
            var files = new MenuItem { Header = AppLanguage.T("文件管理"), IsEnabled = folder.Items.Count > 0 };
            foreach (var child in folder.Items)
            {
                var option = new MenuItem { Header = child.Name, ToolTip = child.Path };
                AddFileActions(option.Items, child); files.Items.Add(option);
            }
            menu.Items.Add(files);
        }
    }
}
