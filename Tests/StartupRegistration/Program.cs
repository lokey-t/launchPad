using LaunchPad.Services;
using System.Xml.Linq;

static void Check(bool condition, string name)
{
    if (!condition) throw new Exception(name);
    Console.WriteLine("PASS " + name);
}

XNamespace ns = "http://schemas.microsoft.com/windows/2004/02/mit/task";
const string executable = @"C:\Apps & Tools\LaunchPad\LaunchPad.exe";
const string sid = "S-1-5-21-100-200-300-1001";
var standard = StartupService.TaskXml(executable, sid);
var elevated = StartupService.TaskXml(executable, sid, true);
var task = XElement.Parse(elevated);
string Value(string name) => task.Descendants(ns + name).First().Value;
Check(Value("RunLevel") == "HighestAvailable", "administrator task requests highest privileges");
Check(XElement.Parse(standard).Descendants(ns + "RunLevel").Single().Value == "LeastPrivilege", "standard task keeps ordinary privileges");
Check(Value("LogonType") == "InteractiveToken" && task.Descendants(ns + "UserId").All(e => e.Value == sid), "task and logon trigger belong to current user without stored credentials");
Check(Value("Delay") == "PT0S" && Value("RunOnlyIfNetworkAvailable") == "false", "logon has no configured delay or network dependency");
Check(Value("Command") == executable && Value("Arguments") == "--autostart" && Value("WorkingDirectory") == Path.GetDirectoryName(executable), "paths containing spaces and XML characters round trip");
Check(Value("DisallowStartIfOnBatteries") == "false" && Value("StopIfGoingOnBatteries") == "false", "battery operation does not prevent startup");
Check(Value("ExecutionTimeLimit") == "PT0S" && Value("MultipleInstancesPolicy") == "IgnoreNew", "resident process is not timed out or duplicated");
Check(StartupService.TaskMatches(elevated, elevated), "unchanged elevated task needs no re-registration");
Check(!StartupService.TaskMatches(standard, elevated) && !StartupService.TaskMatches(elevated, standard), "privilege changes require task update");
Check(!StartupService.TaskMatches(StartupService.TaskXml(@"C:\Other\LaunchPad.exe", sid, true), elevated), "application relocation requires task update");
task.Element(ns + "Settings").Add(new XElement(ns + "AllowStartOnDemand", true));
Check(StartupService.TaskMatches(task.ToString(), elevated), "scheduler supplied defaults do not force task update");
Check(StartupService.RunConfigurationHelper(new[] { "--configure-startup", "arbitrary", sid }) == 1, "helper rejects unknown operations before any system changes");
Check(StartupService.RunConfigurationHelper(new[] { "--configure-startup", "administrator", "S-1-0-0" }) == 2, "helper rejects a different account before any system changes");
