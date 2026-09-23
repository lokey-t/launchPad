using System.Reflection;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Threading;
using LaunchPad.Models;
using LaunchPad.Services;
static class Program
{
    [System.Runtime.InteropServices.DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [System.Runtime.InteropServices.DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr hwnd);
    [System.Runtime.InteropServices.DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr hwnd,int attribute,out int value,int size);
    static void WaitAnimation()
    {
        var frame=new DispatcherFrame();
        var timer=new DispatcherTimer { Interval=TimeSpan.FromMilliseconds(400) };
        timer.Tick+=(_,_)=> { timer.Stop(); frame.Continue=false; };
        timer.Start(); Dispatcher.PushFrame(frame);
    }
    static void Check(bool ok,string text) { if(!ok) throw new Exception(text); Console.WriteLine("PASS "+text); }
    static void Pump() { var frame=new DispatcherFrame(); Dispatcher.CurrentDispatcher.BeginInvoke(DispatcherPriority.ApplicationIdle,new Action(()=>frame.Continue=false)); Dispatcher.PushFrame(frame); }
    [STAThread] static void Main()
    {
        try
        {
            var app=new Application { ShutdownMode=ShutdownMode.OnExplicitShutdown };
            var config=new LauncherConfig { AnimationMode="Off" };
            Check(MotionService.Duration(config,200)==0,"Off disables transitions");
            var fast=new LauncherConfig { AnimationMode="Fast" };
            var balanced=new LauncherConfig { AnimationMode="Balanced" };
            var smooth=new LauncherConfig { AnimationMode="Smooth" };
            Check(MotionService.Easing(fast)==null,"Fast is linear with no easing curve");
            Check(MotionService.Easing(balanced)!=null && MotionService.Easing(smooth)!=null,"Balanced and Smooth use easing");
            if(SystemParameters.ClientAreaAnimation)
                Check(MotionService.Duration(fast,200)==140 && MotionService.Duration(balanced,200)==200 && MotionService.Duration(smooth,200)==300,"mode durations use 0.7, 1.0 and 1.5 multipliers");
            Check(MotionService.Duration(new LauncherConfig { AnimationMode="Optimized" },200)==MotionService.Duration(smooth,200),"legacy Optimized maps to Smooth");
            var hoverIcon=new Border { Width=48, Height=48 };
            IconHoverMotion.SetEnabled(hoverIcon,true);
            // Match the launcher template: the icon is nested below a layout panel.
            var hoverPanel=new StackPanel(); hoverPanel.Children.Add(hoverIcon);
            var hoverTile=new Border { Width=90, Height=90, Tag=new AppItem(), Child=hoverPanel };
            var hoverWindow=new Window { Width=140,Height=140,ShowActivated=false,ShowInTaskbar=false,Content=hoverTile };
            hoverWindow.Show(); Pump();
            var hoverScale=(System.Windows.Media.ScaleTransform)((System.Windows.Media.TransformGroup)hoverIcon.RenderTransform).Children[^1];
            hoverTile.RaiseEvent(new System.Windows.Input.MouseEventArgs(System.Windows.Input.Mouse.PrimaryDevice,Environment.TickCount)
                { RoutedEvent=System.Windows.Input.Mouse.MouseEnterEvent });
            Check(hoverScale.ScaleX>1,"hovering a tile enlarges its icon without changing the tile transform");
            Check(hoverTile.RenderTransform is not System.Windows.Media.ScaleTransform,"hover keeps tile layout transform untouched");
            hoverTile.RaiseEvent(new System.Windows.Input.MouseEventArgs(System.Windows.Input.Mouse.PrimaryDevice,Environment.TickCount)
                { RoutedEvent=System.Windows.Input.Mouse.MouseLeaveEvent });
            WaitAnimation();
            Check(Math.Abs(hoverScale.ScaleX-1)<.001,"icon returns to its original size after hover");
            hoverWindow.Close();
            var window=new Window { Width=240,Height=160,ShowActivated=false,ShowInTaskbar=false,Content=new Border() };
            int initialized=0;
            window.SourceInitialized+=(_,_)=> { initialized++; MotionService.Show(window,config); };
            window.Hide(); // Same cold hidden-window path as --autostart.
            MotionService.Show(window,config);
            Check(initialized==1 && window.IsVisible,"cold show tolerates reentrant show during source creation");
            for(int i=0;i<3;i++) { MotionService.Hide(window,config); MotionService.Show(window,config); }
            Check(initialized==1 && window.IsVisible,"repeated hide/show reuses one window source");
            window.Close();
            var animated=new LauncherConfig { AnimationMode="Balanced" };
            var interrupted=new Window { Width=150,Height=100,ShowInTaskbar=false };
            interrupted.IsVisibleChanged+=(_,_)=> { if(interrupted.IsVisible) MotionService.Hide(interrupted,animated); };
            MotionService.Show(interrupted,animated); WaitAnimation();
            Check(!interrupted.IsVisible && !MotionService.IsClosing(interrupted),"hide during first Show retains its completion and leaves no invisible input window");
            interrupted.Close();
            var glassCard=new Border { CornerRadius=new CornerRadius(16) };
            var glassWindow=new Window { Width=240,Height=160,ShowActivated=false,ShowInTaskbar=false,Content=glassCard };
            using(var material=new WindowMaterialService(glassWindow) { Surface=glassCard })
            {
                material.Apply(new ThemeProfile { Material="Frosted" });
                glassWindow.Hide();
                MotionService.Show(glassWindow,config); Pump();
                Check(material.IsActive,"cold hidden window initializes glass after source creation");
                MotionService.Hide(glassWindow,config); MotionService.Show(glassWindow,config); Pump();
                Check(material.IsActive && glassWindow.IsVisible,"glass survives hide and reopen");
                var source=(System.Windows.Interop.HwndSource)typeof(WindowMaterialService).GetField("_backdrop",BindingFlags.NonPublic|BindingFlags.Instance)!.GetValue(material)!;
                Check(!IsWindowEnabled(source.Handle),"native glass decoration cannot accept input");
                Check(DwmGetWindowAttribute(source.Handle,1,out int nonClient,4)==0 && nonClient==0,
                    "native non-client rendering and its independent shadow are disabled");
                Check(glassCard.Effect is System.Windows.Media.Effects.DropShadowEffect,
                    "glass shadow belongs to the foreground visual tree and shares window opacity");
                for(int i=0;i<30;i++) { MotionService.Hide(glassWindow,animated); MotionService.Show(glassWindow,animated); Pump(); }
                MotionService.Hide(glassWindow,animated); WaitAnimation();
                Check(!glassWindow.IsVisible && !IsWindowVisible(source.Handle),"rapid animated toggles finish with both foreground and glass HWND hidden");
                MotionService.Show(glassWindow,animated); WaitAnimation();
                Check(glassWindow.IsVisible && glassWindow.IsHitTestVisible,"reopening after rapid toggles restores interaction");
                double beforeClose=glassWindow.Opacity;
                MotionService.Hide(glassWindow,animated);
                Check(IsWindowVisible(source.Handle),"glass remains visible when foreground fade begins");
                Check(glassWindow.IsVisible && glassWindow.HasAnimatedProperties && MotionService.IsClosing(glassWindow),
                    "foreground and glass begin closing together without a separate stage");
                MotionService.Show(glassWindow,animated); WaitAnimation();
                Check(IsWindowVisible(source.Handle),"cancelled close restores native glass on reopen");
                Check(glassWindow.IsVisible && glassCard.Effect is System.Windows.Media.Effects.DropShadowEffect restored && restored.Opacity>.2,
                    "reopening cancels simultaneous close and preserves shadow");
                glassWindow.Close();
            }
            var earlyClose=new Window { Width=100,Height=100,ShowInTaskbar=false };
            using(var material=new WindowMaterialService(earlyClose))
            {
                material.Apply(new ThemeProfile { Material="Frosted" });
                earlyClose.Show(); earlyClose.Close(); Pump();
                Check(!material.IsActive,"closing before deferred initialization does not recreate glass");
            }
            using var hotkey=new HotkeyService();
            typeof(HotkeyService).GetMethod("EnsureSource",BindingFlags.NonPublic|BindingFlags.Instance)!.Invoke(hotkey,null);
            var handlers=(Dictionary<int,Action>)typeof(HotkeyService).GetField("_handlers",BindingFlags.NonPublic|BindingFlags.Instance)!.GetValue(hotkey)!;
            int calls=0; handlers[42]=()=>calls++;
            void Send() => typeof(HotkeyService).GetMethod("WndProc",BindingFlags.NonPublic|BindingFlags.Instance)!.Invoke(hotkey,new object[]{IntPtr.Zero,0x0312,new IntPtr(42),IntPtr.Zero,false});
            Send(); Check(calls==0,"hotkey never executes inside native message callback"); Pump(); Check(calls==1,"queued hotkey executes after callback");
            Send(); handlers.Remove(42); Pump(); Check(calls==1,"unregistered pending hotkey is discarded");
            app.Shutdown();
        }
        catch(Exception ex) { Console.Error.WriteLine(ex); Environment.ExitCode=1; }
    }
}
