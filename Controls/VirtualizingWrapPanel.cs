using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Media;

namespace LaunchPad.Controls;

/// <summary>Virtualizes fixed-size tiles while preserving the launcher's pixel-based scrolling coordinates.</summary>
public sealed class VirtualizingWrapPanel : VirtualizingPanel
{
    public static readonly DependencyProperty ItemWidthProperty = DependencyProperty.Register(nameof(ItemWidth), typeof(double), typeof(VirtualizingWrapPanel), new FrameworkPropertyMetadata(82d, FrameworkPropertyMetadataOptions.AffectsMeasure));
    public static readonly DependencyProperty ItemHeightProperty = DependencyProperty.Register(nameof(ItemHeight), typeof(double), typeof(VirtualizingWrapPanel), new FrameworkPropertyMetadata(112d, FrameworkPropertyMetadataOptions.AffectsMeasure));
    public double ItemWidth { get => (double)GetValue(ItemWidthProperty); set => SetValue(ItemWidthProperty, value); }
    public double ItemHeight { get => (double)GetValue(ItemHeightProperty); set => SetValue(ItemHeightProperty, value); }
    public int Columns { get; private set; } = 1;
    public int RealizedCount => InternalChildren.Count;
    public IEnumerable<FrameworkElement> RealizedContainers => InternalChildren.OfType<FrameworkElement>();
    private ScrollViewer _scroll;
    private int _requestedIndex = -1;
    public VirtualizingWrapPanel()
    {
        Loaded += (_, _) => AttachScroll();
        Unloaded += (_, _) => { if (_scroll != null) _scroll.ScrollChanged -= Scrolled; _scroll = null; };
    }
    private void AttachScroll()
    {
        if (_scroll != null) return;
        for (DependencyObject parent = VisualTreeHelper.GetParent(this); parent != null; parent = VisualTreeHelper.GetParent(parent))
            if (parent is ScrollViewer scroll) { _scroll = scroll; scroll.ScrollChanged += Scrolled; break; }
    }
    private void Scrolled(object sender, ScrollChangedEventArgs e)
    {
        if (ReferenceEquals(e.OriginalSource, _scroll) && (e.VerticalChange != 0 || e.ViewportHeightChange != 0 || e.ViewportWidthChange != 0)) InvalidateMeasure();
    }
    protected override Size MeasureOverride(Size available)
    {
        var owner = ItemsControl.GetItemsOwner(this);
        if (owner == null) return new Size();
        AttachScroll();
        double width = double.IsFinite(available.Width) ? available.Width : Math.Max(ItemWidth, owner.ActualWidth);
        Columns = Math.Max(1, (int)(width / Math.Max(1, ItemWidth)));
        int count = owner.Items.Count;
        double height = Math.Ceiling(count / (double)Columns) * ItemHeight;
        double viewport = _scroll?.ViewportHeight > 0 ? _scroll.ViewportHeight : 600;
        double offset = Math.Clamp(_scroll?.VerticalOffset ?? 0, 0, Math.Max(0, height - viewport));
        if (_requestedIndex >= 0)
            offset = Math.Clamp(_requestedIndex / Columns * ItemHeight, 0, Math.Max(0, height - viewport));
        // Small categories retain all containers; large ones keep one extra row on each side.
        int first = count <= 128 ? 0 : Math.Max(0, ((int)(offset / ItemHeight) - 1) * Columns);
        int last = count <= 128 ? count - 1 : Math.Min(count - 1, ((int)Math.Ceiling((offset + viewport) / ItemHeight) + 1) * Columns - 1);
        var generator = ItemContainerGenerator;
        for (int i = InternalChildren.Count - 1; i >= 0; i--)
        {
            int index = owner.ItemContainerGenerator.IndexFromContainer(InternalChildren[i]);
            if (index < 0) { RemoveInternalChildRange(i, 1); continue; }
            var position = generator.GeneratorPositionFromIndex(index);
            if ((index < first || index > last) && !InternalChildren[i].IsKeyboardFocusWithin && !InternalChildren[i].IsMouseCaptureWithin)
            {
                if (generator is IRecyclingItemContainerGenerator recycling) recycling.Recycle(position, 1);
                else generator.Remove(position, 1);
                RemoveInternalChildRange(i, 1);
            }
        }
        if (last >= first)
        {
            var position = generator.GeneratorPositionFromIndex(first);
            using (generator.StartAt(position, GeneratorDirection.Forward, true))
                for (int index = first; index <= last; index++)
                {
                    var child = (UIElement)generator.GenerateNext(out bool created);
                    if (created || !InternalChildren.Contains(child))
                    {
                        int childIndex = 0;
                        while (childIndex < InternalChildren.Count && owner.ItemContainerGenerator.IndexFromContainer(InternalChildren[childIndex]) < index) childIndex++;
                        InsertInternalChild(childIndex, child);
                        child.Opacity = 1; child.IsHitTestVisible = true; child.RenderTransform = Transform.Identity;
                        generator.PrepareItemContainer(child);
                    }
                    child.Measure(new Size(ItemWidth, ItemHeight));
                }
        }
        return new Size(width, height);
    }
    protected override Size ArrangeOverride(Size finalSize)
    {
        for (int i = 0; i < InternalChildren.Count; i++)
        {
            int index = ItemsControl.GetItemsOwner(this).ItemContainerGenerator.IndexFromContainer(InternalChildren[i]);
            if (index >= 0) InternalChildren[i].Arrange(new Rect(index % Columns * ItemWidth, index / Columns * ItemHeight, ItemWidth, ItemHeight));
        }
        return finalSize;
    }
    protected override void OnItemsChanged(object sender, ItemsChangedEventArgs args)
    {
        ItemContainerGenerator.RemoveAll();
        RemoveInternalChildRange(0, InternalChildren.Count);
        InvalidateMeasure();
    }
    public int InsertionIndex(Point point)
    {
        int row = Math.Max(0, (int)Math.Floor(point.Y / ItemHeight));
        int column = Math.Clamp((int)Math.Floor((point.X + ItemWidth / 2) / ItemWidth), 0, Columns);
        return Math.Clamp(row * Columns + column, 0, ItemsControl.GetItemsOwner(this)?.Items.Count ?? 0);
    }
    public void EnsureIndex(int index)
    {
        if (index < 0) return;
        _requestedIndex = index;
        InvalidateMeasure();
        double top = index / Columns * ItemHeight;
        if (_scroll != null)
        {
            if (top < _scroll.VerticalOffset) _scroll.ScrollToVerticalOffset(top);
            else if (top + ItemHeight > _scroll.VerticalOffset + _scroll.ViewportHeight)
                _scroll.ScrollToVerticalOffset(top + ItemHeight - _scroll.ViewportHeight);
            _scroll.UpdateLayout();
        }
        InvalidateMeasure(); UpdateLayout();
        _requestedIndex = -1;
    }
    public static VirtualizingWrapPanel Find(DependencyObject root)
    {
        if (root is VirtualizingWrapPanel panel) return panel;
        for (int i = 0; i < VisualTreeHelper.GetChildrenCount(root); i++)
            if (Find(VisualTreeHelper.GetChild(root, i)) is { } found) return found;
        return null;
    }
}
