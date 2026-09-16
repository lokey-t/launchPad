using System.Globalization;
using System.IO;
using System.Windows;
using System.Windows.Media;
using System.Xml;
using System.Xml.Linq;

namespace LaunchPad.Controls;

/// <summary>Passive monochrome SVG subset; no scripts, references, raster images or external resources.</summary>
public sealed class PluginSvgGraphic
{
    public sealed record Part(Geometry Geometry, bool Fill, bool Stroke, double Width);
    public Rect ViewBox { get; private init; }
    public IReadOnlyList<Part> Parts { get; private init; }
    public static PluginSvgGraphic Parse(string svg)
    {
        if(svg.Length>65536)throw new IOException("Plugin SVG exceeds 64 KB");
        using var reader=XmlReader.Create(new StringReader(svg),new XmlReaderSettings{DtdProcessing=DtdProcessing.Prohibit,XmlResolver=null,MaxCharactersInDocument=65536});
        var root=XDocument.Load(reader).Root;
        if(root?.Name.LocalName!="svg")throw new IOException("Invalid plugin SVG");
        double Number(string text,double fallback=0){if(text==null)return fallback;if(!double.TryParse(text,NumberStyles.Float,CultureInfo.InvariantCulture,out var v)||!double.IsFinite(v)||Math.Abs(v)>4096)throw new IOException("Invalid SVG number");return v;}
        double[] Numbers(string text)=> (text??"").Split(new[]{' ', ',', '\t','\r','\n'},StringSplitOptions.RemoveEmptyEntries).Select(v=>Number(v)).ToArray();
        var box=Numbers((string)root.Attribute("viewBox"));
        if(box.Length!=4||box[2]<=0||box[3]<=0||box[2]>512||box[3]>512)throw new IOException("Plugin SVG requires a valid viewBox");
        var parts=new List<Part>();int elements=0;
        var attributes=new HashSet<string>{"viewBox","width","height","x","y","rx","ry","cx","cy","r","x1","y1","x2","y2","d","points","fill","stroke","stroke-width","stroke-linecap","stroke-linejoin","fill-rule","version"};
        void Visit(XElement element,string fill,string stroke,double width,int depth)
        {
            if(++elements>128||depth>16)throw new IOException("Plugin SVG is too complex");
            if(element.Name.NamespaceName is not ("" or "http://www.w3.org/2000/svg"))throw new IOException("Unsupported SVG namespace");
            foreach(var attribute in element.Attributes().Where(a=>!a.IsNamespaceDeclaration))
                if(attribute.Name.NamespaceName!=""||!attributes.Contains(attribute.Name.LocalName)||attribute.Value.Contains("url(",StringComparison.OrdinalIgnoreCase))throw new IOException("Unsupported SVG attribute");
            fill=(string)element.Attribute("fill")??fill;stroke=(string)element.Attribute("stroke")??stroke;width=Number((string)element.Attribute("stroke-width"),width);
            if(width<0||width>16)throw new IOException("Invalid SVG stroke width");
            double N(string name,double fallback=0)=>Number((string)element.Attribute(name),fallback);
            Geometry geometry=null;
            switch(element.Name.LocalName)
            {
                case "svg": case "g": foreach(var child in element.Elements())Visit(child,fill,stroke,width,depth+1); return;
                case "title": case "desc": return;
                case "path":
                    string data=(string)element.Attribute("d")??"";if(data.Length>16384)throw new IOException("SVG path is too complex");
                    geometry=Geometry.Parse(data);if(geometry is PathGeometry path)path.FillRule=(string)element.Attribute("fill-rule")=="evenodd"?FillRule.EvenOdd:FillRule.Nonzero;break;
                case "rect": geometry=new RectangleGeometry(new Rect(N("x"),N("y"),N("width"),N("height")),N("rx"),N("ry",N("rx")));break;
                case "circle": geometry=new EllipseGeometry(new Point(N("cx"),N("cy")),N("r"),N("r"));break;
                case "ellipse": geometry=new EllipseGeometry(new Point(N("cx"),N("cy")),N("rx"),N("ry"));break;
                case "line": geometry=new LineGeometry(new Point(N("x1"),N("y1")),new Point(N("x2"),N("y2")));break;
                case "polyline": case "polygon":
                    var points=Numbers((string)element.Attribute("points"));if(points.Length<4||points.Length%2!=0)throw new IOException("Invalid SVG points");
                    var figure=new PathFigure{StartPoint=new Point(points[0],points[1]),IsClosed=element.Name.LocalName=="polygon"};
                    for(int i=2;i<points.Length;i+=2)figure.Segments.Add(new LineSegment(new Point(points[i],points[i+1]),true));geometry=new PathGeometry(new[]{figure});break;
                default:throw new IOException("Unsupported SVG element");
            }
            if(element.HasElements)throw new IOException("Invalid nested SVG element");
            var bounds=geometry.Bounds;if(!bounds.IsEmpty&&(!double.IsFinite(bounds.Width)||!double.IsFinite(bounds.Height)||bounds.Width>8192||bounds.Height>8192))throw new IOException("SVG geometry is too large");
            geometry.Freeze();parts.Add(new(geometry,fill!="none",stroke!="none",width));
        }
        try { Visit(root,"currentColor","none",1.75,0); }
        catch(Exception e) when(e is FormatException or ArgumentException or InvalidOperationException){throw new IOException("Invalid plugin SVG geometry",e);}
        return new(){ViewBox=new Rect(box[0],box[1],box[2],box[3]),Parts=parts.AsReadOnly()};
    }
}

public sealed class PluginSvgIcon : FrameworkElement
{
    public static readonly DependencyProperty ForegroundProperty=DependencyProperty.Register(nameof(Foreground),typeof(Brush),typeof(PluginSvgIcon),new FrameworkPropertyMetadata(Brushes.Black,FrameworkPropertyMetadataOptions.AffectsRender));
    public Brush Foreground{get=>(Brush)GetValue(ForegroundProperty);set=>SetValue(ForegroundProperty,value);}
    public PluginSvgGraphic Graphic { get; }
    public const string ManagementPath="M3 3H9V5A3 3 0 0 0 15 5V3H21V9H19A3 3 0 0 0 19 15H21V21H15V19A3 3 0 0 0 9 19V21H3V15H5A3 3 0 0 0 5 9H3Z";
    public static string DefaultPath(string id)=>id switch{
        "launchpad.lan-transfer"=>"M3 7H21M16 2L21 7 16 12M21 17H3M8 12L3 17 8 22",
        "sample.calculator"=>"M5 2H19V22H5ZM5 8H19M8 12H11M9.5 10.5V13.5M14 12H17M8 17L11 20M11 17L8 20M14 17H17M14 20H17",
        "sample.path-tools"=>"M2 7V4H9L12 7H22V20H2ZM8 13H16M13 10L16 13 13 16",_=>ManagementPath};
    public static string Svg(string path)=>$"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" fill=\"none\" stroke=\"currentColor\" stroke-width=\"1.75\" stroke-linecap=\"round\" stroke-linejoin=\"round\"><path d=\"{path}\"/></svg>";
    public PluginSvgIcon(PluginSvgGraphic graphic){Graphic=graphic;Width=22;Height=22;IsHitTestVisible=false;SetResourceReference(ForegroundProperty,"TextPrimaryBrush");}
    public static PluginSvgIcon Create(string path=null,string id=null)
    {
        if(path!=null&&path.EndsWith(".svg",StringComparison.OrdinalIgnoreCase))try{if(new FileInfo(path).Length<=65536)return new(PluginSvgGraphic.Parse(File.ReadAllText(path)));}catch{}
        return new(PluginSvgGraphic.Parse(Svg(DefaultPath(id))));
    }
    protected override void OnRender(DrawingContext dc)
    {
        base.OnRender(dc);var box=Graphic.ViewBox;double scale=Math.Min(ActualWidth/box.Width,ActualHeight/box.Height);
        dc.PushTransform(new TranslateTransform((ActualWidth-box.Width*scale)/2,(ActualHeight-box.Height*scale)/2));dc.PushTransform(new ScaleTransform(scale,scale));dc.PushTransform(new TranslateTransform(-box.X,-box.Y));
        foreach(var part in Graphic.Parts){var pen=part.Stroke?new Pen(Foreground,part.Width){StartLineCap=PenLineCap.Round,EndLineCap=PenLineCap.Round,LineJoin=PenLineJoin.Round}:null;dc.DrawGeometry(part.Fill?Foreground:null,pen,part.Geometry);}
        dc.Pop();dc.Pop();dc.Pop();
    }
}
