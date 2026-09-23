using System.Diagnostics;
using System.Windows;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using LaunchPad.Models;
using LaunchPad.Plugins;
using LaunchPad.Services;
namespace LaunchPad.Controls;
public sealed partial class IconSurface
{
    private IconEffectDefinition _declaration;
    private DrawingGroup _effectDrawing;
    private Size _effectSize;
    private bool _effectFailed;
    private UIElement _interactionHost;
    private static readonly DependencyProperty HoverProgressProperty=DependencyProperty.Register("HoverProgress",typeof(double),typeof(IconSurface),new FrameworkPropertyMetadata(0d,FrameworkPropertyMetadataOptions.AffectsRender));
    private static readonly DependencyProperty PressProgressProperty=DependencyProperty.Register("PressProgress",typeof(double),typeof(IconSurface),new FrameworkPropertyMetadata(0d,FrameworkPropertyMetadataOptions.AffectsRender));
    private static readonly DependencyProperty PulseProgressProperty=DependencyProperty.Register("PulseProgress",typeof(double),typeof(IconSurface),new FrameworkPropertyMetadata(1d,FrameworkPropertyMetadataOptions.AffectsRender));
    private IconEffectOptions EffectOptions=>Profile?.IconEffects?.GetValueOrDefault(Profile.IconBorderMode??"")??new();
    private void RefreshDeclaration()
    {
        StopEffectMotion();_effectDrawing=null;_effectFailed=false;
        _declaration=PluginIconStyles.Current.Find(Profile?.IconBorderMode)?.Effect;
        if(_declaration!=null&&IsLoaded){ConnectEffectInput();StartEffectPulse();}
        else DisconnectEffectInput();
    }
    private void ConnectEffectInput()
    {
        DisconnectEffectInput();
        // IconSurface is deliberately non-hit-testable in launcher templates. Observe its owning item.
        DependencyObject parent=this;UIElement host=this;
        while((parent=VisualTreeHelper.GetParent(parent))!=null)
        {
            if(parent is FrameworkElement tile&&tile.Tag is AppEntry&&tile.IsHitTestVisible){host=tile;break;}
            if(parent is System.Windows.Controls.ListBoxItem item){host=item;break;}
            if(parent is System.Windows.Controls.Button button){host=button;break;}
        }
        _interactionHost=host;
        host.MouseEnter+=EffectEnter;host.MouseLeave+=EffectLeave;
        host.AddHandler(Mouse.PreviewMouseDownEvent,new MouseButtonEventHandler(EffectDown),true);
        host.AddHandler(Mouse.PreviewMouseUpEvent,new MouseButtonEventHandler(EffectUp),true);
        host.LostMouseCapture+=EffectLostCapture;
    }
    private void DisconnectEffectInput()
    {
        if(_interactionHost==null)return;
        _interactionHost.MouseEnter-=EffectEnter;_interactionHost.MouseLeave-=EffectLeave;
        _interactionHost.RemoveHandler(Mouse.PreviewMouseDownEvent,new MouseButtonEventHandler(EffectDown));
        _interactionHost.RemoveHandler(Mouse.PreviewMouseUpEvent,new MouseButtonEventHandler(EffectUp));
        _interactionHost.LostMouseCapture-=EffectLostCapture;_interactionHost=null;
    }
    private void EffectEnter(object sender,MouseEventArgs e)=>AnimateEffect(HoverProgressProperty,1,_declaration?.Hover);
    private void EffectLeave(object sender,MouseEventArgs e){AnimateEffect(HoverProgressProperty,0,_declaration?.Hover);AnimateEffect(PressProgressProperty,0,_declaration?.Press);}
    private void EffectDown(object sender,MouseButtonEventArgs e){if(e.ChangedButton==MouseButton.Left)AnimateEffect(PressProgressProperty,1,_declaration?.Press);}
    private void EffectUp(object sender,MouseButtonEventArgs e){if(e.ChangedButton==MouseButton.Left)AnimateEffect(PressProgressProperty,0,_declaration?.Press);}
    private void EffectLostCapture(object sender,MouseEventArgs e)=>AnimateEffect(PressProgressProperty,0,_declaration?.Press);
    private void AnimateEffect(DependencyProperty property,double target,IconEffectMotion motion)
    {
        if(motion==null||_effectFailed)return;
        var config=(Application.Current as App)?.Config;
        double duration=MotionService.Duration(config,motion.Duration)/DeclarativeIconDrawing.Clamp(EffectOptions.Speed,.25,2,1);
        if(duration<=0){BeginAnimation(property,null);SetValue(property,0d);return;}
        BeginAnimation(property,new DoubleAnimation(target,TimeSpan.FromMilliseconds(duration)){EasingFunction=MotionService.Easing(config)});
    }
    private void StartEffectPulse()
    {
        if(_declaration==null||_effectFailed||!IsVisible||!IsLoaded)return;
        double duration=MotionService.Duration((Application.Current as App)?.Config,_declaration.PulseDuration)/DeclarativeIconDrawing.Clamp(EffectOptions.Speed,.25,2,1);
        if(duration<=0||_declaration.PulseOpacity>=1)return;
        BeginAnimation(PulseProgressProperty,new DoubleAnimation(1,_declaration.PulseOpacity,TimeSpan.FromMilliseconds(duration)){AutoReverse=true,RepeatBehavior=RepeatBehavior.Forever,EasingFunction=MotionService.Easing((Application.Current as App)?.Config)});
    }
    private void StopEffectMotion()
    {
        BeginAnimation(HoverProgressProperty,null);BeginAnimation(PressProgressProperty,null);BeginAnimation(PulseProgressProperty,null);
        SetValue(HoverProgressProperty,0d);SetValue(PressProgressProperty,0d);SetValue(PulseProgressProperty,1d);
    }
    private void DrawDeclaration(DrawingContext dc)
    {
        if(_effectFailed||ActualWidth<=0||ActualHeight<=0)return;
        try
        {
            if(_effectDrawing==null||_effectSize!=RenderSize){_effectSize=RenderSize;var theme=(Profile??new()).Copy();theme.IconBackground=_entry?.IconBackground??theme.IconBackground;theme.IconOpacity=_entry?.IconOpacity??theme.IconOpacity;_effectDrawing=DeclarativeIconDrawing.Create(_declaration,theme,RenderSize,EffectOptions);}
        }
        catch(Exception ex) when(ex is ArgumentException or InvalidOperationException or System.IO.IOException or FormatException or OverflowException)
        {
            _effectFailed=true;StopEffectMotion();Trace.TraceError("Icon effect fallback: {0}",ex.Message);return;
        }
        double hover=(double)GetValue(HoverProgressProperty),press=(double)GetValue(PressProgressProperty);
        var h=_declaration.Hover;var p=_declaration.Press;
        double scale=1+(h.Scale-1)*hover+(p.Scale-1)*press;
        double alpha=Math.Clamp((1+(h.Opacity-1)*hover)*(1+(p.Opacity-1)*press)*(double)GetValue(PulseProgressProperty),0,1);
        var transform=new TransformGroup();transform.Children.Add(new ScaleTransform(scale,scale,ActualWidth/2,ActualHeight/2));transform.Children.Add(new RotateTransform(h.Rotation*hover+p.Rotation*press,ActualWidth/2,ActualHeight/2));transform.Children.Add(new TranslateTransform(h.X*hover+p.X*press,h.Y*hover+p.Y*press));
        dc.PushOpacity(alpha);dc.PushTransform(transform);dc.DrawDrawing(_effectDrawing);dc.Pop();dc.Pop();
    }
}
