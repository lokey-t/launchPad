using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Threading;
using LaunchPad.Models;
using LaunchPad.Services;

namespace LaunchPad;
public partial class MainWindow
{
    private GamepadNavigationService _gamepadNavigation;
    private bool _focusFolderOnOpen;
    private void InitializeNavigation()
    {
        _gamepadNavigation = new GamepadNavigationService();
        Closed += (_,_) => _gamepadNavigation.Dispose();
        FolderCard.IsHitTestVisibleChanged += (_,_) => Dispatcher.BeginInvoke(FocusOpenedFolder, DispatcherPriority.Loaded);
    }
    internal bool HandleNavigationKey(KeyEventArgs e)
    {
        if (_dragging || _folderDragging || _featureDialogOpen || PluginPageHost.IsKeyboardFocusWithin) return false;
        var focused = Keyboard.FocusedElement as FrameworkElement;
        var key = e.Key == Key.System ? e.SystemKey : e.Key;
        if (key == Key.F3) { SearchBox.Focus(); SearchBox.SelectAll(); return true; }
        if (key == Key.F10 && Keyboard.Modifiers == ModifierKeys.None) { if (!e.IsRepeat) Settings_Click(this, new RoutedEventArgs()); return true; }
        if (focused is MenuItem || focused is ComboBox { IsDropDownOpen: true }) return false;
        if (key is Key.Escape or Key.BrowserBack && Keyboard.Modifiers == ModifierKeys.None)
        {
            if (e.IsRepeat) return true;
            if (focused == FolderRenameBox) return false;
            if (FileSearchPanel.IsVisible) { SearchBox.Clear(); SearchBox.Focus(); }
            else if (IsFolderOpen)
            {
                _focusFolderOnOpen = false;
                var folder = _openFolder;
                CloseFolderWithAnim(() => FocusEntry(IconGrid, folder));
            }
            else HideAnimated();
            return true;
        }
        if (Keyboard.Modifiers == ModifierKeys.None && key is Key.Left or Key.Right)
        {
            // Header navigation remains reachable even while the search-results panel is open.
            var header = new FrameworkElement[] { SearchBox, ThemeButton, SettingsBtn }
                .Where(x => x.IsVisible && x.IsEnabled).ToArray();
            int index = Array.IndexOf(header, focused);
            bool leaveText = focused != SearchBox || GamepadNavigationService.IsDispatching ||
                (SearchBox.SelectionLength == 0 && (key == Key.Right ? SearchBox.CaretIndex == SearchBox.Text.Length : SearchBox.CaretIndex == 0));
            if (index >= 0 && leaveText)
            {
                int next = index + (key == Key.Right ? 1 : -1);
                if (next >= 0 && next < header.Length) { header[next].Focus(); header[next].BringIntoView(); return true; }
                if (key == Key.Right) return true;
            }
        }
        if (focused is TextBoxBase || focused is PasswordBox)
        {
            if (focused == SearchBox && SearchBox.Text.Length == 0 && key is Key.Down or Key.Enter)
            { NavigationBehavior.Candidates(IconGrid).FirstOrDefault()?.Focus(); return true; }
            return false;
        }
        if (Keyboard.Modifiers != ModifierKeys.None && !(key == Key.F10 && Keyboard.Modifiers == ModifierKeys.Shift)) return false;
        if (key is Key.PageUp or Key.PageDown)
        {
            if (e.IsRepeat || IsFolderOpen) return true;
            int index = Tabs.IndexOf(_activeTab), step = key == Key.PageUp ? -1 : 1;
            if (Tabs.Count > 0) { SearchBox.Clear(); SelectTab(Tabs[(index + step + Tabs.Count) % Tabs.Count]); Dispatcher.BeginInvoke(() => NavigationBehavior.Candidates(IconGrid).FirstOrDefault()?.Focus(), DispatcherPriority.Loaded); }
            return true;
        }
        if (key == Key.Apps || (key == Key.F10 && Keyboard.Modifiers == ModifierKeys.Shift))
        {
            if (focused?.DataContext is AppEntry && focused.ContextMenu is ContextMenu menu)
            {
                menu.PlacementTarget = focused; menu.IsOpen = true;
                menu.Dispatcher.BeginInvoke(DispatcherPriority.Input, new Action(() =>
                {
                    if (!menu.IsOpen) return;
                    menu.UpdateLayout();
                    menu.Items.OfType<MenuItem>().FirstOrDefault(item => item.IsEnabled && item.Visibility == Visibility.Visible)?.Focus();
                }));
                return true;
            }
        }
        if (key == Key.Enter && focused is Border { DataContext: AppEntry entry })
        {
            if (!e.IsRepeat)
            {
                if (entry is AppFolder folder)
                { _focusFolderOnOpen = true; OpenFolder(folder); FocusOpenedFolder(); }
                else LaunchApp((AppItem)entry);
            }
            return true;
        }
        if (FileSearchPanel.IsVisible && focused is Button { DataContext: AppItem or SearchResultRow }) return false;
        if (key == Key.Enter && focused != null && !e.IsRepeat) return NavigationBehavior.Activate(focused);
        if (key is Key.Up or Key.Down or Key.Left or Key.Right && focused is not Slider && focused is not ComboBox)
        {
            if (!IsFolderOpen && !FileSearchPanel.IsVisible && focused?.DataContext is AppEntry gridEntry &&
                Controls.VirtualizingWrapPanel.Find(IconGrid) is { } panel)
            {
                int index = IconGrid.Items.IndexOf(gridEntry);
                int next = index + (key == Key.Left ? -1 : key == Key.Right ? 1 : key == Key.Up ? -panel.Columns : panel.Columns);
                if (index >= 0 && next >= 0 && next < IconGrid.Items.Count)
                { FocusEntry(IconGrid, IconGrid.Items[next]); return true; }
            }
            return NavigationBehavior.Move(IsFolderOpen ? FolderCard : FileSearchPanel.IsVisible ? FileSearchPanel : Root, key);
        }
        return false;
    }
    private void FocusOpenedFolder()
    {
        if (!_focusFolderOnOpen || !IsFolderOpen || !FolderCard.IsHitTestVisible) return;
        FolderItems.UpdateLayout();
        var first = NavigationBehavior.Candidates(FolderItems).FirstOrDefault();
        if (first != null) { first.Focus(); first.BringIntoView(); _focusFolderOnOpen = false; }
    }
    private void FocusEntry(ItemsControl list, object entry)
    {
        Controls.VirtualizingWrapPanel.Find(list)?.EnsureIndex(list.Items.IndexOf(entry));
        list.UpdateLayout();
        if (list.ItemContainerGenerator.ContainerFromItem(entry) is FrameworkElement container)
            NavigationBehavior.Candidates(container).FirstOrDefault()?.Focus();
    }
}
