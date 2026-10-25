using System.IO;
using LaunchPad.Models;
using LaunchPad.Plugins;
using LaunchPad.Services;
namespace LaunchPad;

public partial class App
{
    public async Task RestoreBackupAsync(BackupPoint point, bool factoryReset = false)
    {
        if (BackupService.Suspended) throw new IOException("Backup or restore is already in progress.");
        BackupService.Suspended = true;
        bool maintenance = false;
        try
        {
            await BackupService.DrainAsync();
            await PluginPageStorage.CaptureAsync();
            await PluginService.Current.BeginMaintenanceAsync(); maintenance = true;
            await PageWebEnvironments.ReleaseAsync(() => _mainWindow?.ReleasePluginPagesForRestore());
            var previous = ConfigService.Serialize(Config);
            var before = ConfigService.Deserialize(previous);
            await Task.Run(() => BackupService.Create(before, $"恢复前 {DateTime.Now:MM-dd HH:mm:ss}"));
            LauncherConfig restored;
            void Commit(LauncherConfig config)
            {
                if (!ConfigService.Save(config)) throw new IOException("Unable to save restored configuration.");
            }
            if (factoryReset)
            {
                restored = new LauncherConfig();
                PluginBackupStorage.Replace(new(), () => Commit(restored));
            }
            else restored = BackupService.RestoreAll(point, Commit);
            // Disk transaction has committed; now refresh the visible application.
            Config = restored;
            AppLanguage.SetLanguage(Config.Language); StartupService.SetEnabled(Config.AutoStart, Config.AutoStartAsAdministrator);
            ApplyTheme(Config.Theme); ReRegisterHotkey(); RefreshMainWindow(); RefreshMainTheme();
            _settingsWindow?.RefreshFromConfig(); ApplyPosition();
        }
        finally
        {
            BackupService.Suspended = false;
            if (maintenance) PluginService.Current.EndMaintenance();
            RefreshCategoryPage();
        }
    }
}
