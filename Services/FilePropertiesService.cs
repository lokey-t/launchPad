using System.ComponentModel;
using System.Runtime.InteropServices;

namespace LaunchPad.Services;

internal static class FilePropertiesService
{
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct ShellExecuteInfo
    {
        public int Size;
        public uint Mask;
        public IntPtr Owner;
        [MarshalAs(UnmanagedType.LPWStr)] public string Verb;
        [MarshalAs(UnmanagedType.LPWStr)] public string File;
        [MarshalAs(UnmanagedType.LPWStr)] public string Parameters;
        [MarshalAs(UnmanagedType.LPWStr)] public string Directory;
        public int Show;
        public IntPtr Instance, IdList;
        [MarshalAs(UnmanagedType.LPWStr)] public string Class;
        public IntPtr ClassKey;
        public uint HotKey;
        public IntPtr Icon, Process;
    }

    [DllImport("shell32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static extern bool ShellExecuteEx(ref ShellExecuteInfo info);

    public static void Show(string path, IntPtr owner)
    {
        var info = new ShellExecuteInfo
        {
            Size = Marshal.SizeOf<ShellExecuteInfo>(),
            Mask = 0x0000000C | 0x00000400, // INVOKEIDLIST and NOASYNC for the properties verb.
            Owner = owner, Verb = "properties", File = path, Show = 1
        };
        if (!ShellExecuteEx(ref info)) throw new Win32Exception(Marshal.GetLastWin32Error());
    }
}
