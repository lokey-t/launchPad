using System.Diagnostics;
using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media.Animation;
using System.Windows.Threading;
using System.Windows.Input;
using System.Windows.Media;
using LaunchPad.Models;
using LaunchPad.Services;

namespace LaunchPad;

public sealed record SearchResultRow(string Name, string Path, string Details, string Glyph) : System.ComponentModel.INotifyPropertyChanged
{
    private ImageSource _icon;
    public ImageSource Icon
    {
        get => _icon;
        set { _icon = value; PropertyChanged?.Invoke(this, new System.ComponentModel.PropertyChangedEventArgs(nameof(Icon))); }
    }
    public event System.ComponentModel.PropertyChangedEventHandler PropertyChanged;
}

public partial class MainWindow
{
    private FileSearchIndex _computerIndex;
    private FileSearchIndex ComputerIndex => _computerIndex ??= FileSearchIndex.Current;
    private CancellationTokenSource _fileSearch;
    private DispatcherTimer _searchRefresh;
    private long _searchIndexVersion = -1;
    private bool _searchBusy;
    private string _lastSearchActivation;
    private long _lastSearchActivationTime;
    private readonly HashSet<string> _openingSearchFiles = new(StringComparer.OrdinalIgnoreCase);
    private void InitializeFileSearch()
    {
        _searchRefresh = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(900) };
        _searchRefresh.Tick += (_, _) =>
        {
            if (!_searchBusy && FileSearchPanel.IsVisible && _searchIndexVersion != ComputerIndex.Version)
                QueueFileSearch(SearchBox.Text.Trim(), false);
        };
        IsVisibleChanged += (_, _) =>
        {
            if (!IsVisible)
            {
                _fileSearch?.Cancel();
                _searchRefresh.Stop();
                _computerIndex?.SetActive(false);
                SearchBox.Clear();
            }
            else if (SearchBox.Text.Trim().Length > 0) QueueFileSearch(SearchBox.Text.Trim());
        };
        Closed += (_, _) => { _fileSearch?.Cancel(); _searchRefresh.Stop(); };
        SearchBox.PreviewKeyDown += (_, e) =>
        {
            if (e.Key == System.Windows.Input.Key.Escape && FileSearchPanel.IsVisible)
            { SearchBox.Clear(); e.Handled = true; }
            else if ((e.Key == Key.Enter || e.Key == Key.Down) && FileSearchPanel.IsVisible)
            {
                if (!e.IsRepeat) SearchResultButtons().FirstOrDefault()?.Focus();
                e.Handled = true;
            }
        };
    }
    private void QueueFileSearch(string query, bool changed = true)
    {
        if (FileSearchPanel == null) return;
        _fileSearch?.Cancel();
        if (query.Length == 0)
        {
            _computerIndex?.SetActive(false);
            FileSearchPanel.Visibility = Visibility.Collapsed;
            AddedSearchResults.ItemsSource = null; ComputerSearchResults.ItemsSource = null;
            _searchRefresh?.Stop(); return;
        }
        bool opening = FileSearchPanel.Visibility != Visibility.Visible;
        FileSearchPanel.Visibility = Visibility.Visible;
        if (changed)
        {
            var preparedQuery = AppSearchMatcher.Prepare(query);
            ComputerIndex.SetPreferredPaths(_app.Config.Categories.SelectMany(c=>c.Entries)
                .SelectMany(e=>e is AppItem item ? new[]{item} : e is AppFolder folder ? folder.Items : Enumerable.Empty<AppItem>())
                .Select(item=>item.Path));
            var added = _app.Config.Categories.SelectMany(c => c.Entries.SelectMany(e => e is AppItem item
                ? new[] { item } : e is AppFolder folder ? folder.Items : Enumerable.Empty<AppItem>())
                .Select(item => (item, category: c.Name)))
                .Select(x=>(x.item,score:AppSearchMatcher.Score(x.item.Name,x.item.Path,preparedQuery)))
                .Where(x => x.score!=int.MaxValue).OrderBy(x=>x.score).ThenBy(x=>x.item.Name)
                .DistinctBy(x => x.item.Id).Take(30).Select(x=>x.item).ToArray();
            AddedSearchResults.ItemsSource = added;
            AddedSearchSection.Visibility = added.Length > 0 ? Visibility.Visible : Visibility.Collapsed;
            ComputerSearchResults.ItemsSource = null;
            FileSearchEmpty.Text = AppLanguage.T("正在搜索…");
            FileSearchEmpty.Visibility = Visibility.Visible;
        }
        if (opening)
        {
            double ms = MotionService.Duration(_app.Config, 160);
            FileSearchPanel.BeginAnimation(OpacityProperty, null);
            FileSearchPanel.Opacity = 1;
            if (ms > 0) FileSearchPanel.BeginAnimation(OpacityProperty,
                new DoubleAnimation(0, 1, TimeSpan.FromMilliseconds(ms)) { EasingFunction = MotionService.Easing(_app.Config) });
        }
        ComputerIndex.SetActive(true);
        ComputerIndex.Start();
        _searchRefresh?.Start();
        _ = SearchComputerAsync(query, changed);
    }
    private async Task SearchComputerAsync(string query, bool debounce)
    {
        var cancel = new CancellationTokenSource(); _fileSearch = cancel; _searchBusy = true;
        try
        {
            if (debounce) await Task.Delay(180, cancel.Token);
            long version = ComputerIndex.Version;
            var results = await ComputerIndex.SearchAsync(query, 100, cancel.Token);
            if (cancel.IsCancellationRequested || SearchBox.Text.Trim() != query || !IsVisible) return;
            var focusedPath = (Keyboard.FocusedElement as Button)?.DataContext is SearchResultRow focusedRow ? focusedRow.Path : null;
            ComputerSearchResults.ItemsSource = results.Files.Select(f => new SearchResultRow(f.Name, f.Path,
                (f.IsDirectory ? AppLanguage.T("文件夹") : FormatSearchSize(f.Length)) + "  ·  " +
                AppLanguage.T("修改时间") + " " + new DateTime(f.ModifiedTicks, DateTimeKind.Utc).ToLocalTime().ToString("yyyy-MM-dd HH:mm"),
                f.IsDirectory ? "\uE8B7" : "\uE8A5")).ToArray();
            if (focusedPath != null)
            {
                var focused = SearchResultButtons().FirstOrDefault(b => b.DataContext is SearchResultRow row && row.Path == focusedPath);
                if (focused != null) focused.Focus(); else SearchBox.Focus();
            }
            var index = ComputerIndex;
            SearchIndexStatus.Text = index.IsIndexing
                ? AppLanguage.T("正在建立本地索引，结果持续补充") + $" · {index.Count:N0}"
                : AppLanguage.T("已索引") + $" {index.Count:N0} · " + AppLanguage.T("匹配") + $" {results.Total:N0}";
            if (index.SkippedDirectories > 0) SearchIndexStatus.Text += " · " + AppLanguage.T("部分目录无权访问或不可用");
            if (index.CacheUnavailable) SearchIndexStatus.Text += " · " + AppLanguage.T("索引缓存暂时无法保存");
            if (index.Failed) SearchIndexStatus.Text += " · " + AppLanguage.T("索引中断，请重新启动应用");
            if (results.Total > 100) SearchIndexStatus.Text += " · " + AppLanguage.T("显示前100项，请输入更多关键词");
            FileSearchEmpty.Text = index.IsIndexing ? AppLanguage.T("索引建立中，暂未找到匹配文件") : AppLanguage.T("未找到匹配文件");
            FileSearchEmpty.Visibility = results.Files.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
            _searchIndexVersion = version;
            _searchBusy = false;
            // Results appear immediately; populate their Shell icons progressively without blocking input.
            var rows = ComputerSearchResults.ItemsSource as SearchResultRow[];
            if (rows != null)
                foreach (var row in rows)
                {
                    var icon = await IconService.GetSystemIconAsync(row.Path, cancel.Token);
                    if (cancel.IsCancellationRequested || !IsVisible || SearchBox.Text.Trim() != query) return;
                    row.Icon = icon;
                }
        }
        catch (OperationCanceledException) { }
        catch (Exception ex)
        {
            if (_fileSearch == cancel) { SearchIndexStatus.Text = AppLanguage.T("搜索暂时不可用"); System.Diagnostics.Trace.WriteLine(ex); }
        }
        finally
        {
            if (_fileSearch == cancel) { _fileSearch = null; _searchBusy = false; }
            cancel.Dispose();
        }
    }
    private static string FormatSearchSize(long bytes) => bytes < 1024 ? $"{bytes} B" : bytes < 1024 * 1024 ? $"{bytes / 1024d:0.#} KB" :
        bytes < 1024L * 1024 * 1024 ? $"{bytes / (1024d * 1024):0.#} MB" : $"{bytes / (1024d * 1024 * 1024):0.#} GB";
    private async void SearchResult_Click(object sender, RoutedEventArgs e)
    {
        if ((sender as FrameworkElement)?.DataContext is not SearchResultRow row || string.IsNullOrWhiteSpace(row.Path)) return;
        if (_openingSearchFiles.Contains(row.Path) || !TryActivateSearchResult(row.Path)) return;
        _openingSearchFiles.Add(row.Path);
        try
        {
            bool exists = await Task.Run(() => File.Exists(row.Path) || Directory.Exists(row.Path));
            if (!exists) { ShowToast(AppLanguage.T("文件已不存在。")); ComputerIndex.Rebuild(); return; }
            Process.Start(new ProcessStartInfo("explorer.exe") { UseShellExecute = true, Arguments = "/select,\"" + Path.GetFullPath(row.Path) + "\"" })?.Dispose();
        }
        catch (Exception ex) { ShowToast(AppLanguage.T("文件操作失败") + ": " + ex.Message); }
        finally { _openingSearchFiles.Remove(row.Path); }
    }
    private bool TryActivateSearchResult(string key)
    {
        long now = Environment.TickCount64;
        // A Button raises Click for each release in a double-click, even after the
        // first activation has completed. Use the user's Windows double-click interval.
        if (string.Equals(_lastSearchActivation, key, StringComparison.OrdinalIgnoreCase)
            && now - _lastSearchActivationTime <= System.Windows.Forms.SystemInformation.DoubleClickTime)
            return false;
        _lastSearchActivation = key;
        _lastSearchActivationTime = now;
        return true;
    }
    private void AddedSearchResult_Click(object sender,RoutedEventArgs e)
    {
        if((sender as FrameworkElement)?.DataContext is AppItem item && TryActivateSearchResult(item.Path))
            LaunchApp(item);
    }
    private List<Button> SearchResultButtons()
    {
        FileSearchPanel.UpdateLayout();
        var buttons = new List<Button>();
        void Collect(DependencyObject parent)
        {
            for (int i = 0; i < VisualTreeHelper.GetChildrenCount(parent); i++)
            {
                var child = VisualTreeHelper.GetChild(parent, i);
                if (child is Button button && button.IsVisible) buttons.Add(button);
                else Collect(child);
            }
        }
        Collect(AddedSearchResults); Collect(ComputerSearchResults);
        return buttons;
    }
    private void SearchResult_KeyDown(object sender, KeyEventArgs e)
    {
        if (sender is not Button button) return;
        if (e.Key == Key.Enter)
        {
            e.Handled = true;
            if (!e.IsRepeat) button.RaiseEvent(new RoutedEventArgs(Button.ClickEvent, button));
            return;
        }
        if (e.Key is not (Key.Left or Key.Right or Key.Up or Key.Down)) return;
        e.Handled = true;
        var buttons = SearchResultButtons();
        int index = buttons.IndexOf(button);
        Button next = null;
        if (e.Key is Key.Left or Key.Right)
        {
            int target = index + (e.Key == Key.Left ? -1 : 1);
            if (target >= 0 && target < buttons.Count) next = buttons[target];
        }
        else
        {
            Point Center(Button b) => b.TranslatePoint(new Point(b.ActualWidth / 2, b.ActualHeight / 2), FileSearchPanel);
            var current = Center(button);
            next = buttons.Where(b => b != button).Select(b => (Button: b, Point: Center(b)))
                .Where(x => e.Key == Key.Down ? x.Point.Y > current.Y + 1 : x.Point.Y < current.Y - 1)
                .OrderBy(x => Math.Abs(x.Point.Y - current.Y)).ThenBy(x => Math.Abs(x.Point.X - current.X))
                .Select(x => x.Button).FirstOrDefault();
        }
        if (next != null) { next.Focus(); next.BringIntoView(); }
        else if (e.Key == Key.Up) SearchBox.Focus();
    }
    private void CloseFileSearch_Click(object sender, RoutedEventArgs e) => SearchBox.Clear();
    private void RebuildFileSearch_Click(object sender, RoutedEventArgs e)
    {
        ComputerIndex.Rebuild(); SearchIndexStatus.Text = AppLanguage.T("正在建立本地索引，结果持续补充");
    }
}
