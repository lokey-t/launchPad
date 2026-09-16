using System.ComponentModel;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Effects;
using LaunchPad.Models;
using LaunchPad.Services;
namespace LaunchPad.Controls;
public sealed partial class IconSurface : Border
{
    public static readonly DependencyProperty ProfileProperty=DependencyProperty.Register(nameof(Profile),typeof(ThemeProfile),typeof(IconSurface),new PropertyMetadata(null,(d,e)=>((IconSurface)d).Refresh()));
    public ThemeProfile Profile { get=>(ThemeProfile)GetValue(ProfileProperty); set=>SetValue(ProfileProperty,value); }
    private AppItem _entry;
    private double _lineWidth;
    private bool _neumorphic;
    private Color _neumorphicColor;
    private DrawingGroup _neumorphicDrawing;
    private Size _drawingSize;
    private void StylesChanged(object sender,EventArgs args)
    {
        if(Dispatcher.CheckAccess())Refresh();else if(!Dispatcher.HasShutdownStarted)Dispatcher.BeginInvoke(new Action(Refresh));
    }
    private void DrawNeumorphic(DrawingContext dc)
    {
        if(_neumorphicDrawing==null||_drawingSize!=RenderSize)
        {
            _drawingSize=RenderSize;_neumorphicDrawing=new DrawingGroup();
            using(var drawing=_neumorphicDrawing.Open())
            {
                double radius=CornerRadius.TopLeft,offset=Math.Clamp(ActualWidth*.055,1.5,4.5),blur=Math.Clamp(ActualWidth*.10,3,8);
                var color=_neumorphicColor;
                Color Mix(Color a,Color b,double t)=>Color.FromRgb((byte)(a.R+(b.R-a.R)*t),(byte)(a.G+(b.G-a.G)*t),(byte)(a.B+(b.B-a.B)*t));
                bool dark=color.R*.299+color.G*.587+color.B*.114<125;
                // Layered soft shadows affect the surface only, never the icon artwork or its layout.
                foreach(var side in new[]{-1,1})for(int layer=14;layer>=1;layer--)
                {
                    double spread=blur*layer/14d;var shade=side<0?Mix(color,Colors.White,dark?.5:1):Mix(color,Colors.Black,dark?.85:.65);
                    shade.A=(byte)(side<0?(dark?7:13):(dark?11:6));
                    drawing.DrawRoundedRectangle(new SolidColorBrush(shade),null,new Rect(side*offset-spread,side*offset-spread,ActualWidth+spread*2,ActualHeight+spread*2),radius+spread,radius+spread);
                }
                var face=new LinearGradientBrush(Mix(color,Colors.White,dark?.025:.01),Mix(color,Colors.Black,dark?.08:.035),new Point(0,0),new Point(1,1));
                drawing.DrawRoundedRectangle(face,null,new Rect(0,0,ActualWidth,ActualHeight),radius,radius);
                var edge=new LinearGradientBrush(Color.FromArgb(dark?(byte)30:(byte)150,255,255,255),Color.FromArgb(dark?(byte)40:(byte)12,0,0,0),new Point(0,0),new Point(1,1));
                if(ActualWidth>1&&ActualHeight>1)drawing.DrawRoundedRectangle(null,new Pen(edge,.7),new Rect(.35,.35,ActualWidth-.7,ActualHeight-.7),radius,radius);
            }
            _neumorphicDrawing.Freeze();
        }
        dc.DrawDrawing(_neumorphicDrawing);
    }
    protected override void OnRender(DrawingContext dc)
    {
        if(_neumorphic&&ActualWidth>0&&ActualHeight>0)DrawNeumorphic(dc);
        base.OnRender(dc);
        if(_declaration!=null)DrawDeclaration(dc);
        if (_lineWidth <= 0 || ActualWidth <= 0 || ActualHeight <= 0) return;
        double half = _lineWidth / 2;
        dc.DrawRoundedRectangle(null, new Pen(BorderBrush, _lineWidth),
            new Rect(-half, -half, ActualWidth + _lineWidth, ActualHeight + _lineWidth),
            CornerRadius.TopLeft + half, CornerRadius.TopLeft + half);
    }
    public IconSurface()
    {
        IsVisibleChanged+=(_,_)=>{StopEffectMotion();if(IsVisible)StartEffectPulse();};
        SetResourceReference(ProfileProperty,"IconAppearanceProfile");
        Loaded+=(_,_)=>{WeakEventManager<PluginIconStyles,EventArgs>.AddHandler(PluginIconStyles.Current,nameof(PluginIconStyles.Changed),StylesChanged);Connect();}; Unloaded+=(_,_)=>{WeakEventManager<PluginIconStyles,EventArgs>.RemoveHandler(PluginIconStyles.Current,nameof(PluginIconStyles.Changed),StylesChanged);Disconnect();DisconnectEffectInput();StopEffectMotion();}; DataContextChanged+=(_,_)=> { if(IsLoaded) Connect(); };
    }
    private void Disconnect() { if(_entry!=null) PropertyChangedEventManager.RemoveHandler(_entry,Changed,""); _entry=null; }
    private void Connect() { Disconnect(); _entry=DataContext as AppItem; if(_entry!=null) PropertyChangedEventManager.AddHandler(_entry,Changed,""); Refresh(); }
    private void Changed(object sender,PropertyChangedEventArgs e) { if(e.PropertyName is "IconBackground" or "IconOpacity") Refresh(); }
    private void Refresh()
    {
        var p=Profile??new ThemeProfile(); var mode=ThemePluginCompatibility.VisibleMode(p); var color=ThemeService.Parse(_entry?.IconBackground??p.IconBackground,"#FFFFFF");
        double alpha=_entry?.IconOpacity??p.IconOpacity; color.A=(byte)Math.Round(255*(double.IsFinite(alpha)?Math.Clamp(alpha,0,1):0));
        RefreshDeclaration();
        _neumorphic=PluginIconStyles.Current.IsNeumorphic(p.IconBorderMode);_neumorphicDrawing=null;
        var surface=ThemeService.Parse(p.Surface,"#FFFFFF");double tint=color.A/255d;
        _neumorphicColor=Color.FromRgb((byte)(surface.R+(color.R-surface.R)*tint),(byte)(surface.G+(color.G-surface.G)*tint),(byte)(surface.B+(color.B-surface.B)*tint));
        Background=_neumorphic?Brushes.Transparent:new SolidColorBrush(color);
        BorderBrush=new SolidColorBrush(ThemeService.Parse(p.IconBorderColor,"#FFFFFF"));
        _lineWidth=mode=="Line" && double.IsFinite(p.IconBorderWidth)?Math.Clamp(p.IconBorderWidth,0,8):0;
        BorderThickness=new Thickness(0);
        InvalidateVisual();
        Effect=mode=="Shadow"?new DropShadowEffect { Color=Colors.Black, Opacity=double.IsFinite(p.IconShadowStrength)?Math.Clamp(p.IconShadowStrength,0,1):.3, BlurRadius=10, ShadowDepth=double.IsFinite(p.IconShadowDepth)?Math.Clamp(p.IconShadowDepth,0,12):3, Direction=double.IsFinite(p.IconShadowDirection)?p.IconShadowDirection:270 }:null;
    }
}
