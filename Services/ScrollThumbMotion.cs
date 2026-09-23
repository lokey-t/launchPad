using System.Windows;
using System.Windows.Controls;
using System.Windows.Media.Animation;

namespace LaunchPad.Services;

public static class ScrollThumbMotion
{
    public static readonly DependencyProperty EnabledProperty=DependencyProperty.RegisterAttached(
        "Enabled",typeof(bool),typeof(ScrollThumbMotion),new PropertyMetadata(false,Changed));
    public static bool GetEnabled(DependencyObject value)=>(bool)value.GetValue(EnabledProperty);
    public static void SetEnabled(DependencyObject value,bool enabled)=>value.SetValue(EnabledProperty,enabled);
    private static void Changed(DependencyObject value,DependencyPropertyChangedEventArgs e)
    {
        if(value is not Border border)return;
        border.MouseEnter-=Hover; border.MouseLeave-=Hover;
        if((bool)e.NewValue) { border.MouseEnter+=Hover; border.MouseLeave+=Hover; }
    }
    private static void Hover(object sender,System.Windows.Input.MouseEventArgs e)
    {
        var border=(Border)sender;
        if(border.Child is not UIElement pill)return;
        var config=(Application.Current as App)?.Config;
        double target=border.IsMouseOver?.62:.28;
        double from=pill.Opacity;
        pill.BeginAnimation(UIElement.OpacityProperty,null);
        pill.SetCurrentValue(UIElement.OpacityProperty,target);
        double duration=MotionService.Duration(config,border.IsMouseOver?120:200);
        if(duration>0) pill.BeginAnimation(UIElement.OpacityProperty,
            new DoubleAnimation(from,target,TimeSpan.FromMilliseconds(duration)){EasingFunction=MotionService.Easing(config)});
    }
}
