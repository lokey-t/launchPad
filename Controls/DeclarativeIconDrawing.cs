using System.Windows;
using System.Windows.Media;
using LaunchPad.Models;
using LaunchPad.Plugins;
using LaunchPad.Services;
namespace LaunchPad.Controls;

/// <summary>Bounded, passive drawing instructions. No XAML, shaders, scripts or file access.</summary>
public static class DeclarativeIconDrawing
{
    public static double Clamp(double value,double min,double max,double fallback)=>double.IsFinite(value)?Math.Clamp(value,min,max):fallback;
    public static DrawingGroup Create(IconEffectDefinition effect,ThemeProfile theme,Size size,IconEffectOptions options)
    {
        IconEffectDefinition.Validate(effect);
        if(!double.IsFinite(size.Width)||!double.IsFinite(size.Height)||size.Width<=0||size.Height<=0||size.Width>512||size.Height>512)throw new ArgumentException("Icon drawing size exceeds limit");
        double strength=Clamp(options?.Strength??1,0,1,1),borderScale=Clamp(options?.BorderScale??1,.25,2,1);
        var drawing=new DrawingGroup();
        using(var dc=drawing.Open())foreach(var layer in effect.Layers)
        {
            Color Color(string token){var color=ThemeService.Parse(token switch {"$surface"=>theme.Surface,"$accent"=>theme.Accent,"$text"=>theme.Text,"$background"=>theme.IconBackground,_=>token},"#FFFFFF");if(token=="$background")color.A=(byte)(color.A*Clamp(theme.IconOpacity,0,1,0));return color;}
            Brush Paint(double opacity=1)
            {
                Brush brush;
                if(layer.Gradient.Count==0)brush=new SolidColorBrush(Color(layer.Color));
                else {double angle=layer.Angle*Math.PI/180,dx=Math.Cos(angle)*.5,dy=Math.Sin(angle)*.5;var gradient=new LinearGradientBrush{StartPoint=new Point(.5-dx,.5-dy),EndPoint=new Point(.5+dx,.5+dy)};foreach(var stop in layer.Gradient)gradient.GradientStops.Add(new GradientStop(Color(stop.Color),stop.Offset));brush=gradient;}
                brush.Opacity=opacity;return brush;
            }
            var rect=new Rect(layer.X,layer.Y,size.Width,size.Height);double radius=Math.Min(size.Width,size.Height)*layer.Radius;
            Geometry Shape(Rect r,double rad)=>layer.Shape=="Ellipse"?new EllipseGeometry(r):new RectangleGeometry(r,rad,rad);
            dc.PushOpacity(layer.Opacity*strength);
            switch(layer.Kind)
            {
                case "Shadow":
                    const int steps=12;
                    for(int i=steps;i>=1;i--){double spread=layer.Blur*i/steps;var expanded=rect;expanded.Inflate(spread,spread);dc.DrawGeometry(Paint(.07),null,Shape(expanded,radius+spread));}
                    break;
                case "Stroke":
                    double width=layer.Width*borderScale;rect.Inflate(width/2,width/2);dc.DrawGeometry(null,new Pen(Paint(),width),Shape(rect,radius+width/2));break;
                case "Noise":
                    dc.PushClip(Shape(rect,radius));var random=new Random(17);var dots=Paint();
                    for(int i=0;i<180;i++)dc.DrawEllipse(dots,null,new Point(rect.X+random.NextDouble()*rect.Width,rect.Y+random.NextDouble()*rect.Height),.45,.45);
                    dc.Pop();break;
                case "Stripes":
                    dc.PushClip(Shape(rect,radius));dc.PushTransform(new RotateTransform(layer.Angle,rect.X+rect.Width/2,rect.Y+rect.Height/2));
                    double extent=Math.Max(rect.Width,rect.Height)*2;var pen=new Pen(Paint(),Math.Max(.25,layer.Width*borderScale));
                    for(double y=-extent;y<extent*2;y+=layer.Spacing)dc.DrawLine(pen,new Point(-extent,y),new Point(extent*2,y));
                    dc.Pop();dc.Pop();break;
                default:dc.DrawGeometry(Paint(),null,Shape(rect,radius));break;
            }
            dc.Pop();
        }
        drawing.Freeze();return drawing;
    }
}
