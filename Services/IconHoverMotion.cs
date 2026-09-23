using System.Windows;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using LaunchPad.Models;

namespace LaunchPad.Services;

/// <summary>Scales only the icon artwork, leaving tile layout and drag transforms alone.</summary>
public static class IconHoverMotion
{
    public static readonly DependencyProperty EnabledProperty = DependencyProperty.RegisterAttached(
        "Enabled", typeof(bool), typeof(IconHoverMotion), new PropertyMetadata(false, Changed));

    public static bool GetEnabled(DependencyObject element) => (bool)element.GetValue(EnabledProperty);
    public static void SetEnabled(DependencyObject element, bool value) => element.SetValue(EnabledProperty, value);

    private sealed class State
    {
        public FrameworkElement Host;
        public ScaleTransform Scale;
        public Transform OriginalTransform;
        public Point OriginalOrigin;
    }

    private static readonly System.Runtime.CompilerServices.ConditionalWeakTable<FrameworkElement, State> States = new();

    private static void Changed(DependencyObject element, DependencyPropertyChangedEventArgs e)
    {
        if (element is not FrameworkElement icon) return;
        icon.Loaded -= Loaded;
        icon.Unloaded -= Unloaded;
        Disconnect(icon);
        if ((bool)e.NewValue)
        {
            icon.Loaded += Loaded;
            icon.Unloaded += Unloaded;
            if (icon.IsLoaded) Connect(icon);
        }
    }

    private static void Loaded(object sender, RoutedEventArgs e) => Connect((FrameworkElement)sender);
    private static void Unloaded(object sender, RoutedEventArgs e) => Disconnect((FrameworkElement)sender);

    private static void Connect(FrameworkElement icon)
    {
        Disconnect(icon);
        DependencyObject node = icon;
        FrameworkElement host = null;
        while ((node = VisualTreeHelper.GetParent(node)) != null)
        {
            if (node is FrameworkElement tile && tile.Tag is AppEntry && tile.IsHitTestVisible)
            {
                host = tile;
                break;
            }
        }
        if (host == null) return;
        var state = States.GetOrCreateValue(icon);
        state.Host = host;
        state.OriginalTransform = icon.RenderTransform;
        state.OriginalOrigin = icon.RenderTransformOrigin;
        state.Scale = new ScaleTransform(1, 1);
        var group = new TransformGroup();
        if (state.OriginalTransform != null) group.Children.Add(state.OriginalTransform);
        group.Children.Add(state.Scale);
        icon.RenderTransformOrigin = new Point(.5, .5);
        icon.RenderTransform = group;
        host.MouseEnter += Enter;
        host.MouseLeave += Leave;
        if (host.IsMouseOver && Mouse.LeftButton != MouseButtonState.Pressed) Animate(icon, true);
    }

    private static void Disconnect(FrameworkElement icon)
    {
        if (!States.TryGetValue(icon, out var state) || state.Host == null) return;
        state.Host.MouseEnter -= Enter;
        state.Host.MouseLeave -= Leave;
        state.Scale.BeginAnimation(ScaleTransform.ScaleXProperty, null);
        state.Scale.BeginAnimation(ScaleTransform.ScaleYProperty, null);
        if (icon.RenderTransform is TransformGroup group && group.Children.Contains(state.Scale))
        {
            icon.RenderTransform = state.OriginalTransform;
            icon.RenderTransformOrigin = state.OriginalOrigin;
        }
        state.Host = null;
        state.Scale = null;
    }

    private static void Enter(object sender, MouseEventArgs e)
    {
        if (Mouse.LeftButton == MouseButtonState.Pressed) return;
        AnimateHost((FrameworkElement)sender, true);
    }

    private static void Leave(object sender, MouseEventArgs e) => AnimateHost((FrameworkElement)sender, false);

    private static void AnimateHost(FrameworkElement host, bool hovered)
    {
        foreach (var child in FindAttachedIcons(host, host)) Animate(child, hovered);
    }

    private static IEnumerable<FrameworkElement> FindAttachedIcons(DependencyObject parent, FrameworkElement host)
    {
        for (int i = 0; i < VisualTreeHelper.GetChildrenCount(parent); i++)
        {
            var child = VisualTreeHelper.GetChild(parent, i);
            if (child is FrameworkElement icon && States.TryGetValue(icon, out var state) && state.Host == host)
                yield return icon;
            foreach (var descendant in FindAttachedIcons(child, host)) yield return descendant;
        }
    }

    private static void Animate(FrameworkElement icon, bool hovered)
    {
        if (!States.TryGetValue(icon, out var state) || state.Scale == null) return;
        double target = hovered ? 1.055 : 1;
        var config = (Application.Current as App)?.Config;
        double duration = MotionService.Duration(config, hovered ? 125 : 155);
        var scale = state.Scale;
        double x = scale.ScaleX, y = scale.ScaleY;
        scale.BeginAnimation(ScaleTransform.ScaleXProperty, null);
        scale.BeginAnimation(ScaleTransform.ScaleYProperty, null);
        scale.ScaleX = scale.ScaleY = target;
        if (duration <= 0) return;
        var easing = MotionService.Easing(config);
        scale.BeginAnimation(ScaleTransform.ScaleXProperty,
            new DoubleAnimation(x, target, TimeSpan.FromMilliseconds(duration)) { EasingFunction = easing });
        scale.BeginAnimation(ScaleTransform.ScaleYProperty,
            new DoubleAnimation(y, target, TimeSpan.FromMilliseconds(duration)) { EasingFunction = easing });
    }
}
