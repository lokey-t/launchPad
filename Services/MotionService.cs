using System.Runtime.CompilerServices;
using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Animation;
using LaunchPad.Models;

namespace LaunchPad.Services;

public static class MotionService
{
    public static double Duration(LauncherConfig config, double balanced)
    {
        if (!SystemParameters.ClientAreaAnimation || config?.AnimationMode == "Off") return 0;
        return balanced * (config?.AnimationMode switch { "Fast" => .7, "Optimized" or "Smooth" => 1.5, _ => 1 });
    }

    public static IEasingFunction Easing(LauncherConfig config) => config?.AnimationMode is "Fast" or "Off" ? null : config?.AnimationMode is "Optimized" or "Smooth"
        ? new QuinticEase { EasingMode = EasingMode.EaseOut }
        : new CubicEase { EasingMode = EasingMode.EaseOut };

    private sealed class State { public int Version; public bool Closing; public bool Showing; public System.Diagnostics.Stopwatch CloseClock; public double CloseDuration; }
    private static readonly ConditionalWeakTable<Window, State> States = new();
    public static bool IsClosing(Window window) => States.GetOrCreateValue(window).Closing;
    public static double BackdropOpacity(Window window)
    {
        var state=States.GetOrCreateValue(window);
        if (!state.Closing || state.CloseClock==null || state.CloseDuration<=0) return window.Opacity;
        // Keep the shared fade, but finish the glass slightly before the foreground.
        double end=state.CloseDuration*.8;
        double ramp=state.CloseDuration*.35;
        double remaining=Math.Clamp((end-state.CloseClock.Elapsed.TotalMilliseconds)/ramp,0,1);
        return window.Opacity*remaining;
    }

    public static void Show(Window window, LauncherConfig config)
    {
        var state = States.GetOrCreateValue(window);
        // Native window/compositor creation can pump messages before Show returns.
        // Never attach the same Window to a second composition target in that interval.
        if (state.Showing) return;
        state.Showing = true;
        try
        {
            if (window.IsVisible && !state.Closing) { window.Activate(); return; }
            int version = ++state.Version;
            state.Closing = false;
            state.CloseClock=null;
            WindowMaterialService.RestoreOpeningShadow(window);
            bool wasVisible = window.IsVisible;
            double opacity = wasVisible ? window.Opacity : 0;
            window.BeginAnimation(UIElement.OpacityProperty, null);
            window.Opacity = opacity;
            window.IsHitTestVisible = true;
            if (!wasVisible) window.Show();
            // A visibility/focus callback may have requested Hide during Show.
            // Do not replace its closing animation and lose its completion callback.
            if (version != state.Version) return;
            Animate(window, config, true, opacity, null);
            window.Activate();
        }
        finally { state.Showing = false; }
    }

    public static void EnterDialog(Window window, LauncherConfig config)
    {
        WindowMaterialService.RestoreOpeningShadow(window);
        ++States.GetOrCreateValue(window).Version;
        Animate(window, config, true, 0, null);
    }

    public static void Hide(Window window, LauncherConfig config, Action finished = null)
    {
        var state = States.GetOrCreateValue(window);
        if (state.Closing) return;
        state.Closing = true;
        state.CloseDuration=Duration(config,160);
        state.CloseClock=System.Diagnostics.Stopwatch.StartNew();
        int version = ++state.Version;
        window.IsHitTestVisible = false;
        Animate(window, config, false, window.Opacity, () =>
        {
            if (version != state.Version) return;
            // Remove the native frame in the same completion as the foreground.
            WindowMaterialService.HideBackdrop(window);
            state.Closing = false;
            if (finished != null) finished(); else window.Hide();
        });
    }
    private static void Animate(Window window, LauncherConfig config, bool opening, double from, Action done)
    {
        double ms = Duration(config, opening ? 220 : 160);
        double to = opening ? 1 : 0;
        window.BeginAnimation(UIElement.OpacityProperty, null);
        window.Opacity = to;
        if (window.Content is FrameworkElement root)
        {
            double previousScale = root.RenderTransform is ScaleTransform previous ? previous.ScaleX : 1;
            root.RenderTransformOrigin = new Point(.5, .5);
            var scale = new ScaleTransform(1, 1);
            root.RenderTransform = scale;
            if (ms > 0)
            {
                double start = opening && from == 0 ? .965 : previousScale, end = opening ? 1 : .975;
                scale.BeginAnimation(ScaleTransform.ScaleXProperty, new DoubleAnimation(start, end, TimeSpan.FromMilliseconds(ms)) { EasingFunction = Easing(config) });
                scale.BeginAnimation(ScaleTransform.ScaleYProperty, new DoubleAnimation(start, end, TimeSpan.FromMilliseconds(ms)) { EasingFunction = Easing(config) });
            }
        }
        if (ms == 0) { done?.Invoke(); return; }
        var animation = new DoubleAnimation(from, to, TimeSpan.FromMilliseconds(ms)) { EasingFunction = Easing(config), FillBehavior = FillBehavior.Stop };
        if (done != null) animation.Completed += (_, _) => done();
        window.BeginAnimation(UIElement.OpacityProperty, animation);
    }
}
