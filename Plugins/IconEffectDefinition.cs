using System.IO;
using System.Text.RegularExpressions;
namespace LaunchPad.Plugins;

public sealed class IconEffectStop { public string Color { get; set; } = "$accent"; public double Offset { get; set; } }
public sealed class IconEffectLayer
{
    public string Kind { get; set; } = "Fill";
    public string Shape { get; set; } = "RoundedRectangle";
    public string Color { get; set; } = "$accent";
    public List<IconEffectStop> Gradient { get; set; } = new();
    public double Angle { get; set; } = 45;
    public double Opacity { get; set; } = 1;
    public double Width { get; set; } = 1;
    public double Blur { get; set; } = 6;
    public double X { get; set; }
    public double Y { get; set; }
    public double Radius { get; set; } = .2;
    public double Spacing { get; set; } = 6;
}
public sealed class IconEffectMotion
{
    public double Duration { get; set; } = 180;
    public double Scale { get; set; } = 1;
    public double Rotation { get; set; }
    public double X { get; set; }
    public double Y { get; set; }
    public double Opacity { get; set; } = 1;
}
public sealed class IconEffectDefinition
{
    public int Version { get; set; } = 1;
    public List<IconEffectLayer> Layers { get; set; } = new();
    public IconEffectMotion Hover { get; set; } = new();
    public IconEffectMotion Press { get; set; } = new();
    public double PulseOpacity { get; set; } = 1;
    public double PulseDuration { get; set; } = 1600;
    public static void Validate(IconEffectDefinition effect)
    {
        void Range(double v,double min,double max){if(!double.IsFinite(v)||v<min||v>max)throw new IOException("Icon effect value out of range");}
        void Color(string c){if(c is not ("$surface" or "$accent" or "$text" or "$background")&&!Regex.IsMatch(c??"",@"^#([0-9a-fA-F]{6}|[0-9a-fA-F]{8})$"))throw new IOException("Invalid icon effect color");}
        void Motion(IconEffectMotion m){if(m==null)throw new IOException("Missing icon motion");Range(m.Duration,50,2000);Range(m.Scale,.8,1.2);Range(m.Rotation,-30,30);Range(m.X,-12,12);Range(m.Y,-12,12);Range(m.Opacity,0,1);}
        if(effect==null||effect.Version!=1||effect.Layers==null||effect.Layers.Count is <1 or >12)throw new IOException("Unsupported icon effect definition");
        foreach(var layer in effect.Layers)
        {
            if(layer==null||layer.Kind is not ("Fill" or "Stroke" or "Shadow" or "Noise" or "Stripes")||layer.Shape is not ("RoundedRectangle" or "Ellipse"))throw new IOException("Unsupported icon effect layer");
            Color(layer.Color);Range(layer.Angle,-360,360);Range(layer.Opacity,0,1);Range(layer.Width,0,8);Range(layer.Blur,0,16);Range(layer.X,-16,16);Range(layer.Y,-16,16);Range(layer.Radius,0,.5);Range(layer.Spacing,3,24);
            if(layer.Gradient==null||layer.Gradient.Count>8||layer.Gradient.Count==1)throw new IOException("Invalid icon gradient");
            double previous=-1;foreach(var stop in layer.Gradient){if(stop==null)throw new IOException("Missing gradient stop");Color(stop.Color);Range(stop.Offset,0,1);if(stop.Offset<previous)throw new IOException("Unordered gradient stops");previous=stop.Offset;}
        }
        Motion(effect.Hover);Motion(effect.Press);Range(effect.PulseOpacity,.3,1);Range(effect.PulseDuration,500,10000);
    }
}
