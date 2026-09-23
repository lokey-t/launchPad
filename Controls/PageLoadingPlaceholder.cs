using System.Windows;
using System.Windows.Controls;
using System.Windows.Media;
using System.Windows.Media.Animation;
using LaunchPad.Services;
namespace LaunchPad.Controls;
public sealed class PageLoadingPlaceholder : Border
{
    private readonly StackPanel _skeleton=new();
    private readonly RotateTransform _rotation=new();
    public event Action Cancel;
    public PageLoadingPlaceholder(string name,LaunchPad.Models.LauncherConfig config)
    {
        Resources.MergedDictionaries.Add(new ResourceDictionary{Source=new Uri("pack://application:,,,/LaunchPad;component/Themes/CategoryPagePicker.xaml")});
        CornerRadius=new CornerRadius(18);Padding=new Thickness(24);SetResourceReference(BackgroundProperty,"PanelBgBrush");
        var root=new StackPanel{VerticalAlignment=VerticalAlignment.Center,MaxWidth=620,HorizontalAlignment=HorizontalAlignment.Stretch};Child=root;
        var heading=new StackPanel{Orientation=Orientation.Horizontal,Margin=new Thickness(0,0,0,22)};
        var ring=new System.Windows.Shapes.Ellipse{Width=26,Height=26,StrokeThickness=2.5,StrokeDashArray=new DoubleCollection{9,5},RenderTransform=_rotation,RenderTransformOrigin=new Point(.5,.5),Margin=new Thickness(0,0,14,0)};ring.SetResourceReference(System.Windows.Shapes.Shape.StrokeProperty,"AccentBrush");heading.Children.Add(ring);
        var labels=new StackPanel();var title=new TextBlock{Text=name,FontSize=17,FontWeight=FontWeights.SemiBold};title.SetResourceReference(TextBlock.ForegroundProperty,"TextPrimaryBrush");labels.Children.Add(title);var hint=new TextBlock{Text=AppLanguage.T("正在准备页面…"),FontSize=12,Margin=new Thickness(0,5,0,0)};hint.SetResourceReference(TextBlock.ForegroundProperty,"TextSecondaryBrush");labels.Children.Add(hint);heading.Children.Add(labels);root.Children.Add(heading);
        Border Line(double width){var line=new Border{Height=9,Width=width,CornerRadius=new CornerRadius(4),HorizontalAlignment=HorizontalAlignment.Left,Margin=new Thickness(0,0,0,14)};line.SetResourceReference(BackgroundProperty,"BorderBrush");return line;}
        var columns=new Grid();columns.ColumnDefinitions.Add(new ColumnDefinition());columns.ColumnDefinitions.Add(new ColumnDefinition());
        for(int i=0;i<2;i++){var lines=new StackPanel{Margin=new Thickness(18)};lines.Children.Add(Line(70));for(int j=0;j<3;j++){var line=Line(j==2?85:120);line.Opacity=.6;lines.Children.Add(line);}var card=new Border{CornerRadius=new CornerRadius(14),BorderThickness=new Thickness(1),Margin=new Thickness(i==0?0:8,0,i==0?8:0,0),Child=lines};card.SetResourceReference(BorderBrushProperty,"BorderBrush");card.SetResourceReference(BackgroundProperty,"SubPanelBgBrush");Grid.SetColumn(card,i);columns.Children.Add(card);}
        _skeleton.Children.Add(columns);root.Children.Add(_skeleton);
        var footer=new DockPanel{Margin=new Thickness(0,20,0,0)};var cancel=new Button{Content=AppLanguage.T("显示文件列表"),Style=(Style)FindResource("PagePickerButton"),FontSize=12,Padding=new Thickness(12,7,12,7)};cancel.Click+=(_,_)=>Cancel?.Invoke();DockPanel.SetDock(cancel,Dock.Right);footer.Children.Add(cancel);var note=new TextBlock{Text=AppLanguage.T("首次打开可能需要片刻"),FontSize=12,VerticalAlignment=VerticalAlignment.Center};note.SetResourceReference(TextBlock.ForegroundProperty,"TextSecondaryBrush");footer.Children.Add(note);root.Children.Add(footer);
        void Motion(){_skeleton.BeginAnimation(OpacityProperty,null);_rotation.BeginAnimation(RotateTransform.AngleProperty,null);_skeleton.Opacity=.65;if(!IsVisible)return;double duration=MotionService.Duration(config,1300);if(duration<=0)return;_skeleton.BeginAnimation(OpacityProperty,new DoubleAnimation(.55,.95,TimeSpan.FromMilliseconds(duration)){ EasingFunction=LaunchPad.Services.MotionService.Easing((System.Windows.Application.Current as LaunchPad.App)?.Config), AutoReverse=true,RepeatBehavior=RepeatBehavior.Forever});_rotation.BeginAnimation(RotateTransform.AngleProperty,new DoubleAnimation(0,360,TimeSpan.FromMilliseconds(duration)){ EasingFunction=LaunchPad.Services.MotionService.Easing((System.Windows.Application.Current as LaunchPad.App)?.Config), RepeatBehavior=RepeatBehavior.Forever});}
        Loaded+=(_,_)=>Motion();IsVisibleChanged+=(_,_)=>Motion();Unloaded+=(_,_)=>{_skeleton.BeginAnimation(OpacityProperty,null);_rotation.BeginAnimation(RotateTransform.AngleProperty,null);};
    }
}
