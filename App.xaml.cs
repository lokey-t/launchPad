using System.Windows;
using System.Windows.Threading;
using LaunchPad.Models;
using LaunchPad.Services;
using Microsoft.Win32;

namespace LaunchPad;

public partial class App : Application
{
    [System.Runtime.InteropServices.DllImport("user32.dll")]
    private static extern IntPtr MonitorFromPoint(NativeMethods.POINT point, uint flags);

    [System.Runtime.InteropServices.DllImport("shcore.dll")]
    private static extern int GetDpiForMonitor(IntPtr monitor, int type, out uint dpiX, out uint dpiY);
    private Mutex _mutex;
    private MainWindow _mainWindow;
    private SettingsWindow _settingsWindow;
    private HotkeyService _hotkey;
    private readonly List<int> _categoryHotkeyIds = new();
    private const int CategoryHotkeyBaseId = 0x0D01;
    private System.Windows.Forms.NotifyIcon _tray;
    private bool _isQuitting;
    private readonly CancellationTokenSource _backupCancellation = new();
    private DispatcherTimer _backupTimer;
    private DispatcherTimer _saveTimer;

    /// <summary>是否正在退出程序（设置窗口据此决定是否允许真正关闭）。</summary>
    public bool IsQuitting => _isQuitting;

    /// <summary>设置窗口当前是否可见（失焦隐藏时判断用）。</summary>
    public bool IsSettingsVisible => _settingsWindow?.IsVisible == true;

    /// <summary>全局配置（所有窗口共享）。</summary>
    public LauncherConfig Config { get; private set; }

    /// <summary>快捷键是否注册成功（供设置页显示）。</summary>
    public bool HotkeyOk { get; private set; }

    protected override void OnStartup(StartupEventArgs e)
    {
        base.OnStartup(e);

        DispatcherUnhandledException += (_, args) =>
        {
            try
            {
                System.IO.File.AppendAllText(
                    System.IO.Path.Combine(System.Environment.GetFolderPath(System.Environment.SpecialFolder.ApplicationData), @"LaunchPad\crash.log"),
                    $"[{DateTime.Now:yyyy-MM-dd HH:mm:ss}] {args.Exception}\r\n\r\n");
            }
            catch { }
            MessageBox.Show($"发生未处理的错误：{args.Exception.Message}", "LaunchPad",
                MessageBoxButton.OK, MessageBoxImage.Error);
            args.Handled = true;
        };

        var shellImport = ExplorerIntegration.GetImportPath(e.Args);
        _mutex = new Mutex(true, "LaunchPad_SingleInstance", out var createdNew);
        if (!createdNew)
        {
            if (shellImport != null)
            {
                if (!BackupFileAssociation.ForwardAdd(shellImport))
                    MessageBox.Show(AppLanguage.T("暂时无法添加文件，请稍后重试。"), "LaunchPad", MessageBoxButton.OK, MessageBoxImage.Information);
                Shutdown(); return;
            }
            var backupFile = e.Args.FirstOrDefault(a => BackupFileAssociation.IsSupported(a));
            if (backupFile != null && BackupFileAssociation.Forward(backupFile)) { Shutdown(); return; }
            if(!e.Args.Contains("--autostart") && !BackupFileAssociation.ForwardShowMain())
                MessageBox.Show("暂时无法唤起主界面，请稍后重试。", "LaunchPad", MessageBoxButton.OK, MessageBoxImage.Information);
            Shutdown();
            return;
        }

        Config = ConfigService.Load();
        AppLanguage.SetLanguage(Config.Language);
        SmoothScrollService.Initialize();
        ApplyTheme(Config.Theme);

        _mainWindow = new MainWindow(this);


        SetupHotkey();
        SetupTray();
        Dispatcher.BeginInvoke(DispatcherPriority.ApplicationIdle, new Action(() => StartupService.SetEnabled(Config.AutoStart, Config.AutoStartAsAdministrator)));
        try { ExplorerIntegration.Register(); BackupFileAssociation.Register(); }
        catch (Exception ex) { System.Diagnostics.Trace.WriteLine("备份文件关联注册失败：" + ex.Message); }
        _ = Task.Run(() => BackupFileAssociation.Listen(path => Dispatcher.BeginInvoke(new Action(() => OpenAssociatedFile(path))), _backupCancellation.Token, () => Dispatcher.BeginInvoke(new Action(ShowMain)), () => Dispatcher.BeginInvoke(new Action(() => { if (ConfigService.Save(Config)) ExitApp(); })), path => Dispatcher.BeginInvoke(new Action(() => AddExplorerFile(path)))));
        _backupTimer = new DispatcherTimer { Interval = TimeSpan.FromSeconds(3) };
        _backupTimer.Tick += (_, _) => BackupService.ScheduleAutomatic(Config);
        _backupTimer.Start();

        if(Config.OnboardingPending)
        {
            Dispatcher.BeginInvoke(new Action(() =>
            {
                new OnboardingWindow(this).ShowDialog();
                ShowMain();
                StartUpdateCheck();
                var backup=e.Args.FirstOrDefault(a => BackupFileAssociation.IsSupported(a));
                if(shellImport!=null) AddExplorerFile(shellImport);
                else if(backup!=null) OpenAssociatedFile(backup);
            }));
            return;
        }
        if (Config.MinimizeToTray && e.Args.Contains("--autostart"))
        {
            _mainWindow.Hide();
        }
        else
        {
            ShowMain();
        }
        var initialBackup = e.Args.FirstOrDefault(a => BackupFileAssociation.IsSupported(a));
        StartUpdateCheck();
        if (shellImport != null) Dispatcher.BeginInvoke(new Action(() => AddExplorerFile(shellImport)));
        else if (initialBackup != null) Dispatcher.BeginInvoke(new Action(() => OpenAssociatedFile(initialBackup)));
    }

    private void AddExplorerFile(string path)
    {
        ShowMain();
        _mainWindow.AddExplorerFile(path);
    }

    private void OpenAssociatedFile(string path)
    {
        if (!System.IO.File.Exists(path)) return;
        OpenSettings();
        _settingsWindow.Activate();
        switch (System.IO.Path.GetExtension(path).ToLowerInvariant())
        {
            case ".qdtplugin": _ = _settingsWindow.OpenPluginFile(path); break;
            case ".qdtstylebackup":
                var theme = new ThemeCenterWindow(this, _settingsWindow);
                theme.Loaded += async (_, _) => await theme.ImportPresetFile(path);
                theme.ShowDialog();
                break;
            case ".qdtbackup": _settingsWindow.OpenBackupFile(path); break;
        }
    }

    private void OpenBackupFile(string path)
    {
        OpenSettings();
        _settingsWindow.Activate();
        _settingsWindow.OpenBackupFile(path);
    }

    public void RestoreConfig(LauncherConfig config)
    {
        if (!ConfigService.Save(config)) throw new System.IO.IOException("恢复配置未能写入磁盘，当前配置保持不变。");
        Config = config;
        AppLanguage.SetLanguage(Config.Language);
        StartupService.SetEnabled(Config.AutoStart, Config.AutoStartAsAdministrator);
        ApplyTheme(Config.Theme);
        ReRegisterHotkey();
        RefreshMainWindow();
        RefreshMainTheme();
        _settingsWindow?.RefreshFromConfig();
        ApplyPosition();
    }

    // ---------- 主界面显隐 ----------

    /// <summary>保存配置并同步开机自启开关。</summary>
    public void SaveConfig()
    {
        if (_saveTimer == null)
        {
            _saveTimer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(250) };
            _saveTimer.Tick += async (_, _) =>
            {
                _saveTimer.Stop();
                try { if (await ConfigService.QueueSave(Config)) BackupService.OnConfigSaved(Config); }
                catch (Exception ex) { ConfigService.NotifyFailure(ex); }
            };
        }
        _saveTimer.Stop(); _saveTimer.Start();
        StartupService.SetEnabled(Config.AutoStart, Config.AutoStartAsAdministrator);
    }

    public void OpenSettings()
    {
        _settingsWindow ??= new SettingsWindow(this);
        _settingsWindow.RefreshFromConfig();
        MotionService.Show(_settingsWindow, Config);
    }

    /// <summary>设置改动后刷新主窗口（分类、尺寸、快捷键标签等）。</summary>
    public void RefreshMainWindow()
    {
        _mainWindow?.ReloadFromConfig();
    }

    public void ShowMain()
    {
        ApplyPosition();
        MotionService.Show(_mainWindow, Config);
        if(_mainWindow.WindowState==WindowState.Minimized) _mainWindow.WindowState=WindowState.Normal;
        _mainWindow.Activate();
        _mainWindow.Topmost = true;
        _mainWindow.Topmost = false;
    }

    public void ToggleMain()
    {
        if (_mainWindow.IsVisible && !MotionService.IsClosing(_mainWindow))
            _mainWindow.HideAnimated();
        else
            ShowMain();
    }

    /// <summary>按配置的弹窗位置重定位主窗口（启动、设置变更时调用；已显示的窗口也立即生效）。</summary>
    public void ApplyPosition()
    {
        var w = _mainWindow;
        double nl = w.Left, nt = w.Top;
        if (Config.Position == "Cursor")
        {
            NativeMethods.GetCursorPos(out var pt);
            var area = System.Windows.Forms.Screen.FromPoint(
                new System.Drawing.Point(pt.X, pt.Y)).WorkingArea;
            // 窗口中心贴近鼠标位置，并钳制在工作区范围内
            var monitor = MonitorFromPoint(pt, 2);
            double scaleX = 1, scaleY = 1;
            if (GetDpiForMonitor(monitor, 0, out var dpiX, out var dpiY) == 0 && dpiX > 0 && dpiY > 0)
            {
                scaleX = dpiX / 96.0;
                scaleY = dpiY / 96.0;
            }
            nl = pt.X / scaleX - w.Width / 2;
            nt = pt.Y / scaleY - w.Height / 2;
            nl = Math.Max(area.Left / scaleX, Math.Min(nl, area.Right / scaleX - w.Width));
            nt = Math.Max(area.Top / scaleY, Math.Min(nt, area.Bottom / scaleY - w.Height));
        }
        else if (Config.Position == "Last" && Config.LastLeft.HasValue && Config.LastTop.HasValue)
        {
            nl = Config.LastLeft.Value;
            nt = Config.LastTop.Value;
            // 上次位置已脱离所有屏幕（显示器拔插/分辨率变化）时回退居中，避免窗口消失
            var vs = System.Windows.Forms.SystemInformation.VirtualScreen;
            bool inside = nl + w.Width > vs.Left && nl < vs.Right
                       && nt + w.Height > vs.Top && nt < vs.Bottom;
            if (!inside)
            {
                var fallback = SystemParameters.WorkArea;
                nl = fallback.Left + (fallback.Width - w.Width) / 2;
                nt = fallback.Top + (fallback.Height - w.Height) / 2;
            }
        }
        else
        {
            var area = SystemParameters.WorkArea;
            nl = area.Left + (area.Width - w.Width) / 2;
            nt = area.Top + (area.Height - w.Height) / 2;
        }
        w.Left = nl;
        w.Top = nt;
    }

    // ---------- 全局热键 ----------

    private void SetupHotkey()
    {
        _hotkey = new HotkeyService();
        Plugins.PluginService.Current.Changed += PluginsChanged;
        _hotkey.Pressed += () => Dispatcher.Invoke(ToggleMain);
        HotkeyOk = _hotkey.Register(Config.HotkeyModifiers, Config.HotkeyKey);
        RegisterCategoryHotkeys();
    }

    /// <summary>注册所有分类的全局快捷键（设置变更后重新调用）。</summary>
    public void RegisterCategoryHotkeys()
    {
        foreach (var id in _categoryHotkeyIds)
            _hotkey.Unregister(id);
        _categoryHotkeyIds.Clear();

        int idx = 0;
        foreach (var cat in Config.Categories)
        {
            if (cat.HotkeyModifiers == 0 || cat.HotkeyKey == 0) { idx++; continue; }
            int id = CategoryHotkeyBaseId + idx;
            var captured = cat;
            bool ok = _hotkey.Register(id, cat.HotkeyModifiers, cat.HotkeyKey, () =>
            {
                Dispatcher.Invoke(() =>
                {
                    // 若已开启"分类快捷键可关闭窗口"，且窗口已打开且当前就是该分类，则关闭窗口
                    if (Config.AllowCategoryHotkeyToClose
                        && _mainWindow.IsVisible && !MotionService.IsClosing(_mainWindow))
                    {
                        var active = _mainWindow.GetActiveCategory();
                        if (active != null && active.Id == captured.Id)
                        {
                            _mainWindow.HideAnimated();
                            return;
                        }
                    }
                    ShowMain();
                    _mainWindow.SelectCategory(captured);
                });
            });
            if (ok) _categoryHotkeyIds.Add(id);
            idx++;
        }
        RegisterPluginHotkeys();
    }

    /// <summary>设置页修改快捷键后重新注册（主热键 + 分类热键）。</summary>
    public bool ReRegisterHotkey()
    {
        _hotkeysSuspended=false;
        HotkeyOk = _hotkey.Register(Config.HotkeyModifiers, Config.HotkeyKey);
        RegisterCategoryHotkeys();
        return HotkeyOk;
    }

    /// <summary>临时注销所有全局热键（打开快捷键捕获弹窗时调用，避免捕获过程中触发热键）。</summary>
    public void SuspendHotkeys() { _hotkeysSuspended=true;_hotkey?.UnregisterAll(); }

    // ---------- 托盘 ----------

    private void SetupTray()
    {
        System.Drawing.Icon trayIcon;
        var res = System.Windows.Application.GetResourceStream(new Uri("Assets/app.ico", UriKind.Relative));
        trayIcon = new System.Drawing.Icon(res.Stream);
        _tray = new System.Windows.Forms.NotifyIcon
        {
            Icon = trayIcon,
            Text = "LaunchPad 应用启动器",
            Visible = true
        };
        _tray.DoubleClick += (_, _) => Dispatcher.Invoke(ShowMain);

        _tray.MouseUp += (_,e) => { if (e.Button == System.Windows.Forms.MouseButtons.Right) Dispatcher.Invoke(ShowTrayMenu); };
    }

    public void ExitApp()
    {
        if (_isQuitting) return;
        _isQuitting = true;
        Shutdown();
    }

    // ---------- 主题 ----------

    public void ApplyTheme(string theme)
    {
        var name = theme switch
        {
            "Dark" => "Dark",
            "System" => IsSystemDark() ? "Dark" : "Light",
            _ => "Light"
        };
        if (Resources.MergedDictionaries.Count > 0)
            Resources.MergedDictionaries[0].Source = new Uri($"Themes/{name}.xaml", UriKind.Relative);
        if (Config != null) ThemeService.Apply(Resources,ThemeService.Global(Config),MotionService.Duration(Config,280));
        _settingsWindow?.RefreshMaterial();
    }

    public void RefreshCategoryPage()=>_mainWindow?.RefreshCategoryPage(true);
    public void RefreshPluginDock() => _mainWindow?.RefreshPluginDock();
    public void OpenPluginSettings() { OpenSettings(); _settingsWindow.OpenPluginPage(); }

    public void RefreshMainTheme() => _mainWindow?.RefreshTheme();

    private static bool IsSystemDark()
    {
        try
        {
            using var key = Registry.CurrentUser.OpenSubKey(
                @"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
            return key?.GetValue("AppsUseLightTheme") is int v && v == 0;
        }
        catch
        {
            return false;
        }
    }

    protected override void OnExit(ExitEventArgs e)
    {
        _saveTimer?.Stop();
        if(_hotkey!=null)Plugins.PluginService.Current.Changed -= PluginsChanged;
        Plugins.PluginService.StopIfStarted();
        FileSearchIndex.StopIfStarted();
        _backupTimer?.Stop();
        _trayMenuHost?.Close();
        _backupCancellation.Cancel();
        // Mutex 冲突/启动失败时 Config 尚未加载，禁止把 null 覆盖写入用户配置
        if (Config != null)
            ConfigService.Save(Config);
        _hotkey?.Dispose();
        _tray?.Dispose();
        base.OnExit(e);
    }
}
