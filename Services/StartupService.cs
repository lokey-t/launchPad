using Microsoft.Win32;
using System.IO;
using System.Runtime.InteropServices;
using System.Security.Principal;
using System.Xml.Linq;
using System.Diagnostics;

namespace LaunchPad.Services;

/// <summary>Current-user, zero-delay logon task with optional elevation; Run fallback is standard-user only.</summary>
public static class StartupService
{
    private const string RunKeyPath = @"Software\Microsoft\Windows\CurrentVersion\Run";
    private static readonly object Gate = new();
    private static string _applied;
    private static Task _pending = Task.CompletedTask;
    private static string UserId { get { using var identity = WindowsIdentity.GetCurrent(); return identity.User.Value; } }
    private static string TaskName => "LaunchPad-Startup-" + UserId;

    internal static string TaskXml(string executable, string userId, bool administrator = false)
    {
        XNamespace ns = "http://schemas.microsoft.com/windows/2004/02/mit/task";
        XElement E(string name, object value) => new(ns + name, value);
        return new XElement(ns + "Task", new XAttribute("version", "1.2"),
            E("RegistrationInfo", E("Description", "LaunchPad: start when the current user signs in.")),
            E("Triggers", E("LogonTrigger", new[]{E("Enabled", true), E("UserId", userId), E("Delay", "PT0S")})),
            E("Principals", new XElement(ns + "Principal", new XAttribute("id", "User"), E("UserId", userId), E("LogonType", "InteractiveToken"), E("RunLevel", administrator ? "HighestAvailable" : "LeastPrivilege"))),
            E("Settings", new[]{ E("MultipleInstancesPolicy", "IgnoreNew"), E("DisallowStartIfOnBatteries", false), E("StopIfGoingOnBatteries", false), E("AllowHardTerminate", false), E("StartWhenAvailable", true), E("RunOnlyIfNetworkAvailable", false), E("Enabled", true), E("ExecutionTimeLimit", "PT0S"), E("Priority", 6)}),
            new XElement(ns + "Actions", new XAttribute("Context", "User"), E("Exec", new[]{E("Command", executable), E("Arguments", "--autostart"), E("WorkingDirectory", Path.GetDirectoryName(executable))}))).ToString();
    }

    public static bool IsEnabled()
    {
        object service = null, folder = null, task = null;
        try
        {
            service = Activator.CreateInstance(Type.GetTypeFromProgID("Schedule.Service"));
            ((dynamic)service).Connect(); folder = ((dynamic)service).GetFolder(@"\");
            task = ((dynamic)folder).GetTask(TaskName);
            if (((dynamic)task).Enabled) return true;
        }
        catch { }
        finally { Release(task); Release(folder); Release(service); }
        try { using var key = Registry.CurrentUser.OpenSubKey(RunKeyPath); return key?.GetValue("LaunchPad") != null; }
        catch { return false; }
    }

    public static void SetEnabled(bool enabled, bool administrator = false)
    {
        // Task Scheduler can be busy during logon. Never wait for its COM calls
        // on the UI thread; serialize changes so the latest setting wins.
        lock (Gate)
            _pending = _pending.ContinueWith(_ =>
            {
                try { ApplyEnabled(enabled, administrator); }
                catch (Exception ex) { Trace.WriteLine("LaunchPad startup: " + ex.Message); }
            },
                CancellationToken.None, TaskContinuationOptions.None, TaskScheduler.Default);
    }

    // Only explicit changes from Settings may prompt for elevation.
    public static Task ConfigureAsync(bool enabled, bool administrator)
    {
        lock (Gate)
        {
            var operation = _pending.ContinueWith(async _ =>
            {
                try { ApplyEnabled(enabled, administrator); }
                catch (Exception ex) when (ex is UnauthorizedAccessException || ex.HResult == unchecked((int)0x80070005))
                {
                    var start = new ProcessStartInfo(Environment.ProcessPath)
                    {
                        UseShellExecute = true, Verb = "runas",
                        Arguments = $"--configure-startup {(enabled ? administrator ? "administrator" : "standard" : "disabled")} {UserId}"
                    };
                    using var process = Process.Start(start) ?? throw new InvalidOperationException("Unable to start startup helper.");
                    await process.WaitForExitAsync();
                    if (process.ExitCode != 0) throw new InvalidOperationException("Startup helper failed: " + process.ExitCode);
                    _applied = Signature(enabled, administrator);
                }
            }, CancellationToken.None, TaskContinuationOptions.None, TaskScheduler.Default).Unwrap();
            _pending = operation;
            return operation;
        }
    }

    // Runs before WPF and single-instance routing. Never accepts an arbitrary executable or task name.
    public static int RunConfigurationHelper(string[] args)
    {
        if (args.Length != 3 || args[0] != "--configure-startup" || args[1] is not ("administrator" or "standard" or "disabled")) return 1;
        try
        {
            using var identity = WindowsIdentity.GetCurrent();
            if (args[2] != identity.User.Value || !new WindowsPrincipal(identity).IsInRole(WindowsBuiltInRole.Administrator)) return 2;
            ApplyEnabled(args[1] != "disabled", args[1] == "administrator");
            return 0;
        }
        catch (Exception ex) { Trace.WriteLine(ex); return 3; }
    }

    private static string Signature(bool enabled, bool administrator) => enabled + "|" + (enabled && administrator) + "|" + Environment.ProcessPath;

    private static void ApplyEnabled(bool enabled, bool administrator)
    {
        var executable = Environment.ProcessPath;
        if (string.IsNullOrEmpty(executable)) throw new InvalidOperationException("Application path unavailable.");
        var signature = Signature(enabled, administrator);
        if (_applied == signature) return; // Saving other settings must not repeatedly register a task.
        object service = null, folder = null, task = null;
        bool taskReady = false;
        bool existingTask = false;
        try
        {
            service = Activator.CreateInstance(Type.GetTypeFromProgID("Schedule.Service"));
            ((dynamic)service).Connect(); folder = ((dynamic)service).GetFolder(@"\");
            if (enabled)
            {
                var xml = TaskXml(executable, UserId, administrator);
                try { task = ((dynamic)folder).GetTask(TaskName); }
                catch (COMException ex) when (ex.HResult == unchecked((int)0x80070002)) { }
                existingTask = task != null;
                // Avoid re-registering an existing elevated task at each launch/save.
                if (task == null || !((dynamic)task).Enabled || !TaskMatches((string)((dynamic)task).Xml, xml))
                {
                    if (administrator)
                    {
                        using var identity = WindowsIdentity.GetCurrent();
                        if (!new WindowsPrincipal(identity).IsInRole(WindowsBuiltInRole.Administrator)) throw new UnauthorizedAccessException();
                    }
                    Release(task); task = null;
                    task = ((dynamic)folder).RegisterTask(TaskName, xml, 6, UserId, null, 3, null);
                }
            }
            else
            {
                try { ((dynamic)folder).DeleteTask(TaskName, 0); }
                catch (COMException ex) when (ex.HResult == unchecked((int)0x80070002)) { }
            }
            taskReady = true;
        }
        catch (Exception ex) when (administrator || !enabled || existingTask || ex is UnauthorizedAccessException || ex.HResult == unchecked((int)0x80070005)) { throw; }
        catch (Exception ex) { System.Diagnostics.Trace.WriteLine("LaunchPad startup task: " + ex.Message); }
        finally { Release(task); Release(folder); Release(service); }
        try
        {
            using var key = Registry.CurrentUser.CreateSubKey(RunKeyPath);
            if (enabled && !taskReady) key.SetValue("LaunchPad", $"\"{executable}\" --autostart");
            else key.DeleteValue("LaunchPad", false);
            if (taskReady) _applied = signature;
        }
        catch (Exception ex) { System.Diagnostics.Trace.WriteLine("LaunchPad startup registration: " + ex.Message); throw; }
    }

    internal static bool TaskMatches(string actual, string expected)
    {
        XNamespace ns = "http://schemas.microsoft.com/windows/2004/02/mit/task";
        var a = XElement.Parse(actual); var b = XElement.Parse(expected);
        // Scheduler normalizes XML and adds defaults; compare the functional fields.
        return new[] { "Triggers", "Principals", "Settings", "Actions" }.All(section =>
            b.Element(ns + section).Descendants().Where(e => !e.HasElements).All(e =>
                a.Element(ns + section)?.Descendants(e.Name).Any(v => v.Value == e.Value) == true));
    }

    private static void Release(object value) { if (value != null && Marshal.IsComObject(value)) Marshal.FinalReleaseComObject(value); }
}
