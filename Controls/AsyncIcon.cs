using System.ComponentModel;
using System.Windows;
using System.Windows.Controls;
using LaunchPad.Models;
using LaunchPad.Services;

namespace LaunchPad.Controls;

/// <summary>Loads only attached, visible image controls; recycled controls never receive stale icons.</summary>
public static class AsyncIcon
{
    public static readonly DependencyProperty EntryProperty = DependencyProperty.RegisterAttached(
        "Entry", typeof(AppItem), typeof(AsyncIcon), new PropertyMetadata(null, Changed));
    private static readonly DependencyProperty StateProperty = DependencyProperty.RegisterAttached(
        "State", typeof(State), typeof(AsyncIcon));
    public static AppItem GetEntry(DependencyObject value) => (AppItem)value.GetValue(EntryProperty);
    public static void SetEntry(DependencyObject value, AppItem entry) => value.SetValue(EntryProperty, entry);
    private static void Changed(DependencyObject value, DependencyPropertyChangedEventArgs e)
    {
        if (value is not Image image) return;
        var state = (State)image.GetValue(StateProperty);
        if (state == null) { state = new State(image); image.SetValue(StateProperty, state); }
        state.Connect();
    }
    private sealed class State
    {
        private readonly Image _image;
        private AppItem _entry;
        private int _version;
        public State(Image image)
        {
            _image = image;
            image.Loaded += (_, _) => Connect();
            image.Unloaded += (_, _) => Disconnect();
            image.IsVisibleChanged += (_, _) => { if (image.IsVisible) Connect(); else Disconnect(); };
        }
        private void Disconnect()
        {
            ++_version;
            if (_entry != null) PropertyChangedEventManager.RemoveHandler(_entry, EntryChanged, "");
            _entry = null;
        }
        public void Connect()
        {
            Disconnect();
            if (!_image.IsLoaded || !_image.IsVisible) return;
            _entry = GetEntry(_image);
            if (_entry != null) PropertyChangedEventManager.AddHandler(_entry, EntryChanged, "");
            Load();
        }
        private void EntryChanged(object sender, PropertyChangedEventArgs e)
        {
            if (e.PropertyName is nameof(AppItem.CustomIconPath) or nameof(AppItem.Path)) Load();
        }
        private async void Load()
        {
            int version = ++_version;
            _image.Source = null;
            var entry = _entry;
            if (entry == null) return;
            try
            {
                var icon = await IconService.GetIconAsync(entry.Path, entry.CustomIconPath);
                if (version == _version && _image.IsVisible) _image.Source = icon;
            }
            catch (Exception ex) { System.Diagnostics.Trace.WriteLine("Icon load: " + ex.Message); }
        }
    }
}
