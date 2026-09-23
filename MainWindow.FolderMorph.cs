using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Windows.Threading;
using LaunchPad.Models;
using LaunchPad.Services;

namespace LaunchPad;
public partial class MainWindow
{
    private AppItem _mergePreviewItem;
    private Border _mergePreviewVisual;
    private FrameworkElement _mergePreviewSource;

    private void UpdateMergePreview()
    {
        if (_mergePreviewItem == _dropMergeApp) return;
        ClearMergePreview(true);
        if (_dropMergeApp == null || _dragEntry is not AppItem) return;
        if (IconGrid.ItemContainerGenerator.ContainerFromItem(_dropMergeApp) is not FrameworkElement source) return;
        var folder = new AppFolder { Name = _dropMergeApp.Name + " 等", Items = new() { _dropMergeApp } };
        var visual = CreateDragPreview(folder, false);
        var point = source.TranslatePoint(new Point(), DragLayer);
        Canvas.SetLeft(visual, point.X); Canvas.SetTop(visual, point.Y);
        Panel.SetZIndex(visual, 180);
        DragLayer.Children.Add(visual);
        _mergePreviewItem = _dropMergeApp; _mergePreviewVisual = visual; _mergePreviewSource = source;
        AnimateMorph(visual, .65, 1, 0, 1);
        source.BeginAnimation(UIElement.OpacityProperty, new DoubleAnimation(source.Opacity, 0,
            TimeSpan.FromMilliseconds(MotionService.Duration(_app.Config, 180))) { EasingFunction=LaunchPad.Services.MotionService.Easing((System.Windows.Application.Current as LaunchPad.App)?.Config) });
    }

    private void ClearMergePreview(bool animate)
    {
        var visual = _mergePreviewVisual; var source = _mergePreviewSource;
        _mergePreviewItem = null; _mergePreviewVisual = null; _mergePreviewSource = null;
        if (visual == null) return;
        if (source != null)
        {
            source.BeginAnimation(UIElement.OpacityProperty, null);
            source.Opacity = 1;
            if (animate) AnimateMorph(source, .8, 1, 0, 1);
        }
        if (animate) AnimateMorph(visual, 1, .65, visual.Opacity, 0, () => DragLayer.Children.Remove(visual));
        else DragLayer.Children.Remove(visual);
    }

    private void AnimateMorph(FrameworkElement visual, double fromScale, double toScale,
        double fromOpacity, double toOpacity, Action completed = null)
    {
        var duration = TimeSpan.FromMilliseconds(MotionService.Duration(_app.Config, 200));
        if (duration.TotalMilliseconds <= 0) { visual.Opacity = toOpacity; completed?.Invoke(); return; }
        var scale = new ScaleTransform(fromScale, fromScale);
        visual.RenderTransformOrigin = new Point(.5, .5); visual.RenderTransform = scale;
        scale.BeginAnimation(ScaleTransform.ScaleXProperty, new DoubleAnimation(fromScale, toScale, duration) { EasingFunction = MotionService.Easing(_app.Config) });
        scale.BeginAnimation(ScaleTransform.ScaleYProperty, new DoubleAnimation(fromScale, toScale, duration) { EasingFunction = MotionService.Easing(_app.Config) });
        var opacity = new DoubleAnimation(fromOpacity, toOpacity, duration) { EasingFunction=LaunchPad.Services.MotionService.Easing((System.Windows.Application.Current as LaunchPad.App)?.Config) };
        opacity.Completed += (_, _) => { visual.Opacity = toOpacity; visual.BeginAnimation(UIElement.OpacityProperty, null); completed?.Invoke(); };
        visual.BeginAnimation(UIElement.OpacityProperty, opacity);
    }

    private void AnimateFolderCollapse(AppFolder folder, AppItem remaining)
    {
        if (!IsVisible || EntryMoveService.Owner(_app.Config, folder) == null) return;
        if (IconGrid.ItemContainerGenerator.ContainerFromItem(folder) is not FrameworkElement source) return;
        // Keep a separate model for the outgoing visual: the real folder is cleared at commit.
        var snapshot = new AppFolder { Name = folder.Name, Items = new(folder.Items) };
        var outgoing = CreateDragPreview(snapshot, false);
        var point = source.TranslatePoint(new Point(), DragLayer);
        Canvas.SetLeft(outgoing, point.X); Canvas.SetTop(outgoing, point.Y);
        Panel.SetZIndex(outgoing, 170); DragLayer.Children.Add(outgoing);
        Dispatcher.BeginInvoke(DispatcherPriority.Loaded, new Action(() =>
        {
            if (!IsVisible) { DragLayer.Children.Remove(outgoing); return; }
            IconGrid.UpdateLayout();
            if (IconGrid.ItemContainerGenerator.ContainerFromItem(remaining) is FrameworkElement target)
                AnimateMorph(target, .55, 1, 0, 1);
            AnimateMorph(outgoing, 1, .65, 1, 0, () => DragLayer.Children.Remove(outgoing));
        }));
    }
}
