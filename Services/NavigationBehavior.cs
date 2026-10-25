using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Documents;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Automation.Peers;
using System.Windows.Automation.Provider;

namespace LaunchPad.Services;

public static class NavigationBehavior
{
    public static readonly DependencyProperty FocusTargetProperty = DependencyProperty.RegisterAttached(
        "FocusTarget", typeof(FrameworkElement), typeof(NavigationBehavior), new PropertyMetadata(null));
    public static void SetFocusTarget(DependencyObject element, FrameworkElement value) => element.SetValue(FocusTargetProperty, value);
    public static FrameworkElement GetFocusTarget(DependencyObject element) => (FrameworkElement)element.GetValue(FocusTargetProperty);

    public static List<FrameworkElement> Candidates(DependencyObject root)
    {
        var result = new List<FrameworkElement>();
        void Visit(DependencyObject parent)
        {
            for (int i = 0; i < VisualTreeHelper.GetChildrenCount(parent); i++)
            {
                var child = VisualTreeHelper.GetChild(parent, i);
                if (child is FrameworkElement f && (!f.IsVisible || !f.IsEnabled || !f.IsHitTestVisible)) continue;
                if (child is FrameworkElement e && e.Focusable && e.ActualWidth > 0 && e.ActualHeight > 0 &&
                    child is ButtonBase or TextBoxBase or ComboBox or Slider or ListBoxItem or TreeViewItem or Border)
                    result.Add(e);
                else Visit(child);
            }
        }
        Visit(root); return result;
    }
    public static bool Move(FrameworkElement scope, Key key)
    {
        if (!scope.IsMeasureValid || !scope.IsArrangeValid) scope.UpdateLayout();
        var items = Candidates(scope);
        if (items.Count == 0) return false;
        var current = Keyboard.FocusedElement as FrameworkElement;
        if (current == null || !items.Contains(current)) { items[0].Focus(); items[0].BringIntoView(); return true; }
        Point Center(FrameworkElement e) => e.TranslatePoint(new Point(e.ActualWidth / 2, e.ActualHeight / 2), scope);
        var origin = Center(current);
        bool horizontal = key is Key.Left or Key.Right;
        int sign = key is Key.Left or Key.Up ? -1 : 1;
        var next = items.Where(e => e != current).Select(e => (Element: e, Point: Center(e)))
            .Select(x => (x.Element, Forward: sign * (horizontal ? x.Point.X-origin.X : x.Point.Y-origin.Y),
                Across: Math.Abs(horizontal ? x.Point.Y-origin.Y : x.Point.X-origin.X)))
            .Where(x => x.Forward > 1)
            .OrderBy(x => x.Forward + x.Across * 3).Select(x => x.Element).FirstOrDefault();
        if (next != null) { next.Focus(); next.BringIntoView(); }
        return true;
    }
    public static bool Activate(FrameworkElement element)
    {
        if (element is ComboBox combo) { combo.IsDropDownOpen = !combo.IsDropDownOpen; return true; }
        var peer = UIElementAutomationPeer.CreatePeerForElement(element);
        if (peer?.GetPattern(PatternInterface.Toggle) is IToggleProvider toggle) { toggle.Toggle(); return true; }
        if (peer?.GetPattern(PatternInterface.Invoke) is IInvokeProvider invoke) { invoke.Invoke(); return true; }
        if (peer?.GetPattern(PatternInterface.SelectionItem) is ISelectionItemProvider selection) { selection.Select(); return true; }
        return false;
    }
    public static void Apply(Window window)
    {
        bool keyboard = false;
        FocusRing ring = null;
        AdornerLayer layer = null;
        void Clear() { if (ring != null) layer?.Remove(ring); ring = null; layer = null; }
        void Refresh()
        {
            Clear();
            if (!keyboard || Keyboard.FocusedElement is not FrameworkElement target || !target.IsVisible) return;
            target = GetFocusTarget(target) ?? target;
            layer = AdornerLayer.GetAdornerLayer(target);
            if (layer == null) return;
            ring = new FocusRing(target); layer.Add(ring);
        }
        window.GotKeyboardFocus += (_,_) => Refresh();
        window.PreviewMouseDown += (_,_) => { keyboard = false; Clear(); };
        window.Deactivated += (_,_) => { keyboard = false; Clear(); };
        window.Closed += (_,_) => Clear();
        window.PreviewKeyDown += (_,e) =>
        {
            if (e.Handled) return;
            var key = e.Key == Key.System ? e.SystemKey : e.Key;
            if (key is Key.Up or Key.Down or Key.Left or Key.Right or Key.Enter or Key.PageUp or Key.PageDown)
            { keyboard = true; Refresh(); }
            if (key == Key.Enter && e.IsRepeat && Keyboard.FocusedElement is not TextBoxBase)
            { e.Handled = true; return; }
            if (window is MainWindow main)
            {
                if (main.HandleNavigationKey(e)) e.Handled = true;
                return;
            }
            if (Keyboard.Modifiers != ModifierKeys.None) return;
            var focused = Keyboard.FocusedElement as FrameworkElement;
            if (key is Key.Escape or Key.BrowserBack && focused is not MenuItem && focused is not ComboBox { IsDropDownOpen: true } && focused is not TextBox { IsReadOnly: true })
            { window.Close(); e.Handled = true; return; }
            if (focused is TextBox textbox)
            {
                if (!textbox.AcceptsReturn && !textbox.IsReadOnly && key is Key.Up or Key.Down)
                    e.Handled = Move(window, key);
                return;
            }
            if (focused is TextBoxBase || focused is PasswordBox || focused is ComboBox { IsDropDownOpen: true } || focused is MenuItem) return;
            if (key is Key.Escape or Key.BrowserBack) { window.Close(); e.Handled = true; }
            else if (key == Key.Enter && focused != null && !e.IsRepeat) e.Handled = Activate(focused);
            else if (key is Key.Up or Key.Down or Key.Left or Key.Right && !(focused is Slider && key is Key.Left or Key.Right) &&
                !(focused is ComboBox or ListBoxItem && key is Key.Up or Key.Down) && focused is not TreeViewItem)
                e.Handled = Move(window, key);
        };
    }
    private sealed class FocusRing : Adorner
    {
        public FocusRing(UIElement target) : base(target) { IsHitTestVisible = false; }
        protected override void OnRender(DrawingContext dc)
        {
            var brush = (AdornedElement as FrameworkElement)?.TryFindResource("AccentBrush") as Brush ?? Brushes.DodgerBlue;
            var rect = new Rect(AdornedElement.RenderSize); rect.Inflate(-1,-1);
            if (rect.Width > 0 && rect.Height > 0) dc.DrawRoundedRectangle(null, new Pen(brush, 2), rect, 9, 9);
        }
    }
}
