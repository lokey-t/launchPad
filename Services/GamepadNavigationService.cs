using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Input;
using System.Windows.Threading;

namespace LaunchPad.Services;

public sealed class GamepadKeyTracker
{
    private Key _held;
    private long _next;
    public Key Read(ushort buttons, short x, short y, long now, bool seed = false)
    {
        Key key = Decode(buttons, x, y);
        if (seed) { _held = key; _next = long.MaxValue; return Key.None; }
        if (key != _held)
        {
            _held = key; _next = now + 250;
            return key;
        }
        if (key is Key.Up or Key.Down or Key.Left or Key.Right && now >= _next)
        { _next = now + 75; return key; }
        return Key.None;
    }
    public static Key Decode(ushort buttons, short x, short y)
    {
        if ((buttons & 0x1000) != 0) return Key.Enter;
        if ((buttons & 0x2000) != 0 || (buttons & 0x20) != 0) return Key.Escape;
        if ((buttons & 0x4000) != 0) return Key.Apps;
        if ((buttons & 0x8000) != 0) return Key.F3;
        if ((buttons & 0x10) != 0) return Key.F10;
        if ((buttons & 0x100) != 0) return Key.PageUp;
        if ((buttons & 0x200) != 0) return Key.PageDown;
        if ((buttons & 1) != 0) return Key.Up;
        if ((buttons & 2) != 0) return Key.Down;
        if ((buttons & 4) != 0) return Key.Left;
        if ((buttons & 8) != 0) return Key.Right;
        // A navigation dead zone avoids drift and selects one axis for diagonal movement.
        if (Math.Max(Math.Abs((int)x), Math.Abs((int)y)) < 10000) return Key.None;
        return Math.Abs((int)x) > Math.Abs((int)y) ? (x > 0 ? Key.Right : Key.Left) : (y > 0 ? Key.Up : Key.Down);
    }
}

public sealed record GamepadReading(bool Connected, ushort Buttons = 0, short X = 0, short Y = 0);

// Independent workers keep an unplugged/slow controller slot from delaying a connected one.
public sealed class GamepadPoller : IDisposable
{
    private readonly CancellationTokenSource _stop = new();
    private readonly GamepadReading[] _latest = Enumerable.Range(0,4).Select(_ => new GamepadReading(false)).ToArray();
    private readonly AutoResetEvent[] _wake = Enumerable.Range(0,4).Select(_ => new AutoResetEvent(false)).ToArray();
    private volatile bool _foreground;
    public bool Foreground
    {
        get => _foreground;
        set
        {
            if (_foreground == value || Volatile.Read(ref _disposed) != 0) return;
            _foreground = value;
            foreach (var signal in _wake) signal.Set();
        }
    }
    public Task Completion { get; }
    public GamepadPoller(Func<int, GamepadReading> read)
    {
        var token = _stop.Token;
        Completion = Task.WhenAll(Enumerable.Range(0,4).Select(slot => Task.Factory.StartNew(() =>
        {
            var waits = new WaitHandle[] { token.WaitHandle, _wake[slot] };
            while (!token.IsCancellationRequested)
            {
                GamepadReading reading;
                try { reading = read(slot); }
                catch (Exception ex) { System.Diagnostics.Trace.WriteLine(ex); reading = new(false); }
                Volatile.Write(ref _latest[slot], reading);
                int delay = !reading.Connected ? 1000 : Foreground ? 8 : 100;
                if (WaitHandle.WaitAny(waits, delay) == 0) break;
            }
        }, CancellationToken.None, TaskCreationOptions.LongRunning, TaskScheduler.Default)));
    }
    public GamepadReading Latest(int slot) => Volatile.Read(ref _latest[slot]);
    private int _disposed;
    public void Dispose()
    {
        if (Interlocked.Exchange(ref _disposed, 1) != 0) return;
        _stop.Cancel();
        _ = Completion.ContinueWith(_ => { _stop.Dispose(); foreach (var signal in _wake) signal.Dispose(); }, TaskScheduler.Default);
    }
}

public sealed class GamepadNavigationService : IDisposable
{
    [StructLayout(LayoutKind.Sequential)] private struct Pad { public ushort Buttons; public byte LeftTrigger, RightTrigger; public short X, Y, RightX, RightY; }
    [StructLayout(LayoutKind.Sequential)] private struct State { public uint Packet; public Pad Pad; }
    [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    [DllImport("xinput1_4.dll", EntryPoint="XInputGetState")] private static extern uint GetState(uint index, out State state);
    [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    [DllImport("xinput9_1_0.dll", EntryPoint="XInputGetState")] private static extern uint GetLegacyState(uint index, out State state);
    private static uint Read(uint index, out State state)
    {
        try { return GetState(index, out state); }
        catch (DllNotFoundException) { try { return GetLegacyState(index, out state); } catch (DllNotFoundException) { state = default; return 1167; } }
    }
    private readonly DispatcherTimer _timer = new(DispatcherPriority.Input) { Interval = TimeSpan.FromMilliseconds(16) };
    private readonly GamepadKeyTracker[] _trackers = Enumerable.Range(0,4).Select(_=>new GamepadKeyTracker()).ToArray();
    private readonly bool[] _connected = new bool[4];
    private readonly GamepadPoller _poller;
    private Window _previousWindow;
    private bool _disposed;
    private readonly Application _application;
    private void Activated(object sender, EventArgs e)
    {
        if (_disposed) return;
        _timer.Interval = TimeSpan.FromMilliseconds(16);
        _timer.Dispatcher.BeginInvoke(new Action(() => { if (!_disposed) Tick(null, EventArgs.Empty); }));
    }
    public GamepadNavigationService()
    {
        _application = Application.Current;
        if (_application != null) _application.Activated += Activated;
        _poller = new GamepadPoller(slot =>
        {
            uint status = Read((uint)slot, out var state);
            return new GamepadReading(status == 0, state.Pad.Buttons, state.Pad.X, state.Pad.Y);
        });
        _timer.Tick += Tick; _timer.Start();
    }
    private void Tick(object sender, EventArgs e)
    {
        if (_disposed) return;
        var window = Application.Current?.Windows.OfType<Window>().FirstOrDefault(w => w.IsActive && w.IsVisible && w.IsEnabled);
        _poller.Foreground = window != null;
        if (window == null)
        {
            _timer.Interval = TimeSpan.FromMilliseconds(250);
            _previousWindow = null; return;
        }
        _timer.Interval = TimeSpan.FromMilliseconds(16);
        bool seed = _previousWindow != window;
        _previousWindow = window;
        Key action = Key.None;
        for (int i = 0; i < 4; i++)
        {
            var sample = _poller.Latest(i);
            var key = _trackers[i].Read(sample.Buttons, sample.X, sample.Y, Environment.TickCount64, seed || !_connected[i]);
            _connected[i] = sample.Connected;
            if (sample.Connected && action == Key.None) action = key;
        }
        if (action != Key.None) Dispatch(window, action);
    }
    public static bool IsDispatching { get; private set; }
    public static void Dispatch(Window window, Key key)
    {
        // Routed WPF input never injects keystrokes into another process.
        if (!window.IsActive || !window.IsVisible || !window.IsEnabled) return;
        var target = Keyboard.FocusedElement as UIElement;
        if (target == null || !target.IsVisible || (Window.GetWindow(target) is Window owner && owner != window) || PresentationSource.FromVisual(target) == null) target = window;
        var source = PresentationSource.FromVisual(target);
        if (source == null) return;
        bool previous = IsDispatching;
        IsDispatching = true;
        try
        {
        var down = new KeyEventArgs(Keyboard.PrimaryDevice, source, Environment.TickCount, key) { RoutedEvent = Keyboard.PreviewKeyDownEvent };
        target.RaiseEvent(down);
        if (!down.Handled) { down.RoutedEvent = Keyboard.KeyDownEvent; target.RaiseEvent(down); }
        var up = new KeyEventArgs(Keyboard.PrimaryDevice, source, Environment.TickCount, key) { RoutedEvent = Keyboard.PreviewKeyUpEvent };
        target.RaiseEvent(up);
        if (!up.Handled) { up.RoutedEvent = Keyboard.KeyUpEvent; target.RaiseEvent(up); }
        }
        finally { IsDispatching = previous; }
    }
    public void Dispose() { _disposed = true; _timer.Stop(); _timer.Tick -= Tick; if (_application != null) _application.Activated -= Activated; _poller.Dispose(); }
}
