using System.IO;
using System.Reflection;
using System.Text.Json;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Threading;
using LaunchPad;
using LaunchPad.Controls;
using LaunchPad.Models;
using LaunchPad.Plugins;
using LaunchPad.Services;
class PreviewApp:App { protected override void OnStartup(StartupEventArgs e){} protected override void OnExit(ExitEventArgs e){} }
class Check
{
 static void Assert(bool value,string text){if(!value)throw new Exception(text);Console.WriteLine("PASS "+text);}
 static void Reject(Action action,string text){bool rejected=false;try{action();}catch{rejected=true;}Assert(rejected,text);}
 static void Pump(int ms){var frame=new DispatcherFrame();var timer=new DispatcherTimer{Interval=TimeSpan.FromMilliseconds(ms)};timer.Tick+=(_,_)=>{timer.Stop();frame.Continue=false;};timer.Start();Dispatcher.PushFrame(frame);}
 static IEnumerable<T> Find<T>(DependencyObject root) where T:DependencyObject {if(root is T found)yield return found;for(int i=0;i<VisualTreeHelper.GetChildrenCount(root);i++)foreach(var child in Find<T>(VisualTreeHelper.GetChild(root,i)))yield return child;}
 static DependencyProperty DP(string name)=>(DependencyProperty)typeof(IconSurface).GetField(name,BindingFlags.Static|BindingFlags.NonPublic).GetValue(null);
 [STAThread]static void Main(string[] args)
 {
  var root=Path.Combine(Path.GetTempPath(),"LaunchPad-DeclarativeEffects-"+Guid.NewGuid().ToString("N"));Directory.CreateDirectory(root);typeof(ConfigService).GetProperty("DataDirectory",BindingFlags.Static|BindingFlags.NonPublic).SetValue(null,root);
  var app=new PreviewApp();var config=new LauncherConfig{AnimationMode="Balanced"};typeof(App).GetProperty("Config").SetValue(app,config);app.ShutdownMode=ShutdownMode.OnExplicitShutdown;
  var resources=System.Xml.Linq.XDocument.Load("App.xaml").Root.Elements().Single().Elements().Single();app.Resources=(ResourceDictionary)System.Windows.Markup.XamlReader.Parse(resources.ToString().Replace("Source=\"Themes/","Source=\"pack://application:,,,/LaunchPad;component/Themes/"));
  var service=PluginService.Current;service.Install(args[0]);Assert(PluginIconStyles.Current.Styles.Count==0,"installed but disabled package contributes nothing");service.SetEnabled("launchpad.creative-icon-effects",true);var styles=PluginIconStyles.Current.Styles.ToArray();Assert(styles.Length==3&&service.RunningCount==0,"three custom layer compositions enable with no process");
  var manifest=service.Inspect(args[0]);void Invalid(Action<PluginManifest> change,string message){var copy=JsonSerializer.Deserialize<PluginManifest>(JsonSerializer.Serialize(manifest));change(copy);Reject(()=>PluginService.ReadManifest(JsonSerializer.Serialize(copy)),message);}
  Invalid(m=>m.IconStyles[0].Effect.Version=2,"future effect schema rejected clearly");Invalid(m=>m.IconStyles[0].Effect.Layers[0].Color="https://example.com/a","external color resources rejected");Invalid(m=>m.IconStyles[0].Effect.Layers[0].Kind="Script","executable layer rejected");Invalid(m=>m.IconStyles[0].Effect.Layers=Enumerable.Range(0,13).Select(_=>new IconEffectLayer()).ToList(),"excess layer budget rejected");Invalid(m=>m.IconStyles[0].Effect.Press.Scale=200,"unbounded animation rejected");Invalid(m=>m.IconStyles[0].Effect.Layers[0].Blur=-1,"invalid blur rejected");Invalid(m=>m.IconStyles[0].Effect.Layers[0].Gradient=new(){new(){Offset=.8},new(){Offset=.2}},"unordered gradient rejected");
  var profile=new ThemeProfile{IconBorderMode=styles[0].Mode,IconEffects=new(){[styles[0].Mode]=new(){Strength=.7,Speed=1.2}}};var copyProfile=profile.Copy();copyProfile.IconEffects[styles[0].Mode].Strength=.2;Assert(profile.IconEffects[styles[0].Mode].Strength==.7,"draft effect parameters deep copied");
  config.GlobalTheme=profile;var category=new AppCategory{ThemeOverride=copyProfile};category.ThemeOverride.OverrideIcons=true;Assert(ThemeService.Resolve(config,category).IconEffects[styles[0].Mode].Strength==.2&&ThemeService.Resolve(config,null).IconEffects[styles[0].Mode].Strength==.7,"category effect overrides are isolated");
  var preset=ThemePresetService.Save(profile,"Effect test");var exported=Path.Combine(root,"effect.qdtstylebackup");ThemePresetService.Export(preset,exported);var imported=ThemePresetService.Load(ThemePresetService.Import(exported));Assert(imported.IconBorderMode==profile.IconBorderMode&&imported.IconEffects[styles[0].Mode].Strength==.7,"theme export/import retains effect selection and parameters");
  var rows=new StackPanel();
  foreach(bool dark in new[]{false,true})
  {
   var row=new StackPanel{Orientation=Orientation.Horizontal,Margin=new Thickness(20)};rows.Children.Add(new Border{Background=dark?new SolidColorBrush(Color.FromRgb(35,39,48)):new SolidColorBrush(Color.FromRgb(237,241,245)),Child=row});
   foreach(var style in styles)
   {
    var column=new StackPanel{Width=170,Margin=new Thickness(5,20,5,20)};row.Children.Add(column);var p=new ThemeProfile{Surface=dark?"#232730":"#EDF1F5",Text=dark?"#E8EBF2":"#243448",Accent=dark?"#9CAFFF":"#517CCA",IconBorderMode=style.Mode};
    var child=new TextBlock{Text="✦",FontSize=32,Foreground=dark?Brushes.White:Brushes.SteelBlue,HorizontalAlignment=HorizontalAlignment.Center,VerticalAlignment=VerticalAlignment.Center};
    column.Children.Add(new IconSurface{Width=64,Height=64,CornerRadius=new CornerRadius(12),Profile=p,Child=child,HorizontalAlignment=HorizontalAlignment.Center});column.Children.Add(new TextBlock{Text=style.Name,Foreground=dark?Brushes.White:Brushes.Black,Margin=new Thickness(0,20,0,0),HorizontalAlignment=HorizontalAlignment.Center});
   }
  }
  rows.Measure(new Size(580,350));rows.Arrange(new Rect(0,0,580,350));rows.UpdateLayout();var bitmap=new RenderTargetBitmap(580,350,96,96,PixelFormats.Pbgra32);bitmap.Render(rows);var encoder=new PngBitmapEncoder();encoder.Frames.Add(BitmapFrame.Create(bitmap));using(var file=File.Create("obj/declarative-effects-preview.png"))encoder.Save(file);
  var sample=new IconSurface{Width=64,Height=64,Profile=profile,IsHitTestVisible=false,Child=new Border{Width=44,Height=44}};var tile=new Border{Tag=new AppItem{Name="test"},Background=Brushes.Transparent,Child=sample};var owner=new Window{Width=200,Height=160,Left=-10000,Top=-10000,ShowInTaskbar=false,Content=tile};owner.Show();Pump(50);
  Assert(ReferenceEquals(typeof(IconSurface).GetField("_interactionHost",BindingFlags.Instance|BindingFlags.NonPublic).GetValue(sample),tile),"launcher item receives input even with non-hit-testable icon");
  tile.RaiseEvent(new MouseEventArgs(Mouse.PrimaryDevice,0){RoutedEvent=Mouse.MouseEnterEvent});Pump(350);Assert((double)sample.GetValue(DP("HoverProgressProperty"))>.9||!SystemParameters.ClientAreaAnimation,"hover animation reaches requested state");Assert(sample.Child.RenderSize==new Size(44,44)&&sample.RenderTransform.Value.IsIdentity,"animation leaves artwork and layout transforms intact");
  tile.RaiseEvent(new MouseButtonEventArgs(Mouse.PrimaryDevice,0,MouseButton.Left){RoutedEvent=Mouse.PreviewMouseDownEvent});Pump(220);Assert((double)sample.GetValue(DP("PressProgressProperty"))>.9||!SystemParameters.ClientAreaAnimation,"press animation reaches requested state");tile.RaiseEvent(new MouseButtonEventArgs(Mouse.PrimaryDevice,0,MouseButton.Left){RoutedEvent=Mouse.PreviewMouseUpEvent});Pump(220);Assert((double)sample.GetValue(DP("PressProgressProperty"))<.01,"release resets pressed decoration");
  var definition=styles[0].Effect;int previousVersion=definition.Version;definition.Version=99;sample.Profile=profile.Copy();sample.UpdateLayout();var fallback=new RenderTargetBitmap(64,64,96,96,PixelFormats.Pbgra32);fallback.Render(sample);Assert((bool)typeof(IconSurface).GetField("_effectFailed",BindingFlags.Instance|BindingFlags.NonPublic).GetValue(sample),"drawing failure falls back without crashing");definition.Version=previousVersion;
  config.AnimationMode="Off";sample.Profile=profile.Copy();tile.RaiseEvent(new MouseEventArgs(Mouse.PrimaryDevice,0){RoutedEvent=Mouse.MouseEnterEvent});Pump(50);Assert((double)sample.GetValue(DP("HoverProgressProperty"))==0&&(double)sample.GetValue(DP("PulseProgressProperty"))==1,"motion off disables hover and pulse");
  config.AnimationMode="Balanced";sample.Profile=profile.Copy();owner.Hide();Pump(30);Assert((double)sample.GetValue(DP("PulseProgressProperty"))==1,"hidden surface stops repeating animation");
  service.SetEnabled(manifest.Id,false);Assert(PluginIconStyles.Current.Styles.Count==0&&sample.Profile.IconBorderMode==profile.IconBorderMode,"disable preserves selection and removes effect");service.SetEnabled(manifest.Id,true);Assert(PluginIconStyles.Current.Find(profile.IconBorderMode)!=null,"reenable restores contribution");
  owner.Show();config.AnimationMode="Off";
  bool editorChecked=false;Exception editorError=null;var timer=new DispatcherTimer{Interval=TimeSpan.FromMilliseconds(150)};timer.Tick+=(_,_)=>{var editor=app.Windows.Cast<Window>().FirstOrDefault(w=>w.Title==AppLanguage.T("图标外观"));if(editor==null)return;timer.Stop();try{var sliders=Find<Slider>(editor).ToList();Assert(sliders.Count>=5,"editor exposes effect parameters using existing slider style");var strength=sliders.First(s=>s.Minimum==0&&s.Maximum==1&&Math.Abs(s.Value-.7)<.001);strength.Value=.45;editor.UpdateLayout();var view=(FrameworkElement)editor.Content;var shot=new RenderTargetBitmap((int)Math.Ceiling(view.ActualWidth),(int)Math.Ceiling(view.ActualHeight),96,96,PixelFormats.Pbgra32);shot.Render(view);var png=new PngBitmapEncoder();png.Frames.Add(BitmapFrame.Create(shot));using(var f=File.Create("obj/declarative-effects-editor.png"))png.Save(f);var save=Find<Button>(editor).First(b=>b.Content is string text&&text==AppLanguage.T("保存"));editorChecked=true;save.RaiseEvent(new RoutedEventArgs(Button.ClickEvent));}catch(Exception ex){editorError=ex;editor.DialogResult=false;}};timer.Start();bool saved=IconAppearanceEditor.Show(owner,profile);timer.Stop();if(editorError!=null)throw editorError;Assert(editorChecked&&saved&&Math.Abs(profile.IconEffects[styles[0].Mode].Strength-.45)<.001,"effect editor saves adjusted parameter");
  service.Uninstall(manifest.Id);Assert(PluginIconStyles.Current.Styles.Count==0,"uninstall restores base appearance");
  System.Threading.SynchronizationContext.SetSynchronizationContext(new DispatcherSynchronizationContext());
  var center=new ThemeCenterWindow(app,owner);center.Show();
  foreach(bool accept in new[]{false,true})
  {
   int count=ThemePresetService.List().Count;bool prompted=false;
   var confirmation=new DispatcherTimer{Interval=TimeSpan.FromMilliseconds(50)};
   confirmation.Tick+=(_,_)=>{var dialog=app.Windows.Cast<Window>().FirstOrDefault(w=>w.Title==AppLanguage.T("主题插件提示"));if(dialog==null)return;prompted=true;confirmation.Stop();Find<Button>(dialog).First(b=>b.Content is string label&&label==AppLanguage.T(accept?"确定":"取消")).RaiseEvent(new RoutedEventArgs(Button.ClickEvent));};
   confirmation.Start();var importTask=center.ImportPresetFile(exported);var deadline=DateTime.UtcNow.AddSeconds(12);while(!importTask.IsCompleted&&DateTime.UtcNow<deadline)Pump(20);confirmation.Stop();Assert(importTask.IsCompleted,"theme dependency prompt completes");importTask.GetAwaiter().GetResult();
   Assert(prompted&&ThemePresetService.List().Count==count+(accept?1:0),accept?"confirming missing plugin imports theme":"cancelling missing plugin prompt does not import theme");
  }
  center.Close();Pump(100);owner.Close();Console.WriteLine("ALL DECLARATIVE EFFECT CHECKS PASSED");
 }
}
