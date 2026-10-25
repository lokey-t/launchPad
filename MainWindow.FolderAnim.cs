using System;
using System.Collections.Generic;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Controls.Primitives;
using System.Windows.Input;
using System.Windows.Media;
using System.Windows.Media.Animation;
using System.Linq;
using LaunchPad.Models;
using LaunchPad.Services;

namespace LaunchPad
{
    public partial class MainWindow
    {
        private readonly ScaleTransform _folderScale = new();
        private readonly TranslateTransform _folderTranslation = new();
        private int _folderTransitionVersion;
        private bool _folderClosing;
        private Rect _folderOrigin;
        private sealed class MovingIcon
        {
            public Border Glyph;
            public Panel Parent;
            public Border Placeholder;
            public Rect Small, Large;
            public ScaleTransform Scale;
            public TranslateTransform Position;
            public bool HoverEnabled;
            public Point OriginalOrigin;
            public double OriginalWidth, OriginalHeight;
            public Thickness OriginalPadding, SmallPadding;
            public CornerRadius OriginalRadius, SmallRadius;
        }
        private readonly List<MovingIcon> _movingIcons = new();
        private readonly List<ScaleTransform> _labelScales = new();
        private readonly List<FrameworkElement> _thumbnailDetails = new();
        private RectangleGeometry _morphClip;

        // Move the actual glyph elements to a temporary render layer. No screenshots or duplicate icons.
        private void PrepareMovingIcons(bool opening)
        {
            if (_movingIcons.Count != 0) return;
            FolderOverlay.UpdateLayout();
            var small = GetFolderOrigin();
            var expanded = new Rect(FolderCard.Margin.Left, FolderCard.Margin.Top, FolderCard.Width, FolderCard.Height);
            _morphClip = new RectangleGeometry(opening ? small : expanded, 12, 12);
            FolderMorphLayer.Clip = _morphClip;
            var thumbs = FindInContainer(_openFolderContainer, "FItems") as ItemsControl;
            // 缩略格尺寸随图标档位变化，第 5 项及以后从 2×2 预览块下方逐格浮现
            double cell = ThumbCell, innerSize = ThumbInner, cellPad = (cell - innerSize) / 2.0;
            Point blockOrigin = thumbs != null
                ? thumbs.TranslatePoint(new Point(), Root)
                : new Point(small.X + (small.Width - 2.0 * cell) / 2.0, small.Y + (small.Height - 2.0 * cell) / 2.0);
            for (int i = 0; i < FolderItems.Items.Count; i++)
            {
                var container = FolderItems.ItemContainerGenerator.ContainerFromIndex(i) as FrameworkElement;
                var glyph = FindInContainer(container, "FolderGlyph") as Border;
                if (glyph?.Parent is not Panel parent) continue;
                // Hover uses a centered scale. Morph coordinates are absolute and
                // require a top-left origin; suspend hover while reparenting glyphs.
                bool hoverEnabled=IconHoverMotion.GetEnabled(glyph);
                IconHoverMotion.SetEnabled(glyph,false);
                var originalOrigin=glyph.RenderTransformOrigin;
                glyph.RenderTransformOrigin=new Point();
                var point = glyph.TranslatePoint(new Point(), FolderCard);
                var large = new Rect(point.X + expanded.X, point.Y + expanded.Y, glyph.ActualWidth, glyph.ActualHeight);
                // Entries beyond the 2x2 preview emerge from below the card's clipping boundary.
                // i<4 用实际缩略图位置；i>=4 从格子底边下方逐格浮现，确保被裁剪不可见
                double originY = i < 4
                    ? blockOrigin.Y + (i / 2) * cell + cellPad
                    : small.Bottom + 32 + (i / 2 - 2) * cell;
                var origin = new Rect(blockOrigin.X + (i % 2) * cell + cellPad,
                    originY, innerSize, innerSize);
                Border thumbnail = null;
                if (i < 4 && thumbs?.ItemContainerGenerator.ContainerFromIndex(i) is FrameworkElement thumbContainer &&
                    FindInContainer(thumbContainer, "ThumbGlyph") is Border thumb)
                {
                    thumbnail = thumb;
                    origin = thumb.TransformToAncestor(Root).TransformBounds(new Rect(thumb.RenderSize));
                }
                double originalWidth = glyph.Width, originalHeight = glyph.Height;
                var originalPadding = glyph.Padding; var originalRadius = glyph.CornerRadius;
                var smallPadding = thumbnail?.Padding ?? new Thickness(1);
                var smallRadius = thumbnail?.CornerRadius ?? new CornerRadius(8);
                var placeholder = new Border { Width = glyph.ActualWidth, Height = glyph.ActualHeight };
                int index = parent.Children.IndexOf(glyph);
                glyph.DataContext = glyph.DataContext;
                glyph.Opacity = glyph.DataContext == _dragEntry ? 0 : 1;
                parent.Children.RemoveAt(index);
                parent.Children.Insert(index, placeholder);
                var initial = opening ? origin : large;
                // Resize the surface itself: scaling a large border also scales its padding,
                // stroke and effects, so it cannot match the real thumbnail at the endpoint.
                glyph.SetCurrentValue(FrameworkElement.WidthProperty, initial.Width);
                glyph.SetCurrentValue(FrameworkElement.HeightProperty, initial.Height);
                glyph.Padding = opening ? smallPadding : originalPadding;
                glyph.CornerRadius = opening ? smallRadius : originalRadius;
                var scale = new ScaleTransform(1, 1);
                var position = new TranslateTransform(initial.X, initial.Y);
                var transform = new TransformGroup();
                transform.Children.Add(scale); transform.Children.Add(position);
                glyph.RenderTransform = transform;
                FolderMorphLayer.Children.Add(glyph);
                _movingIcons.Add(new MovingIcon { Glyph = glyph, Parent = parent, Placeholder = placeholder,
                    Small = origin, Large = large, Scale = scale, Position = position,
                    HoverEnabled=hoverEnabled, OriginalOrigin=originalOrigin,
                    OriginalWidth=originalWidth, OriginalHeight=originalHeight,
                    OriginalPadding=originalPadding, SmallPadding=smallPadding,
                    OriginalRadius=originalRadius, SmallRadius=smallRadius });
                foreach (var label in parent.Children.OfType<TextBlock>())
                {
                    var labelScale = new ScaleTransform(opening ? 0 : 1, opening ? 0 : 1);
                    label.RenderTransformOrigin = new Point(.5, 0);
                    label.RenderTransform = labelScale;
                    _labelScales.Add(labelScale);
                }
            }
            var titleScale = new ScaleTransform(opening ? 0 : 1, opening ? 0 : 1);
            FolderTitle.RenderTransformOrigin = new Point(.5, .5);
            FolderTitle.RenderTransform = titleScale;
            _labelScales.Add(titleScale);
            // Preserve the thumbnail's actual caption and count styling at the handoff.
            // These details are outside the expanding content, so reveal them before it ends.
            foreach (var name in new[] { "FNameBottom", "FBadge" })
            {
                var source = FindInContainer(_openFolderContainer, name);
                if (source == null || source.Visibility != Visibility.Visible || source.ActualWidth <= 0) continue;
                var bounds = source.TransformToAncestor(Root).TransformBounds(new Rect(source.RenderSize));
                var detail = new System.Windows.Shapes.Rectangle
                {
                    Width=bounds.Width, Height=bounds.Height,
                    Fill=new VisualBrush(source) { Stretch=Stretch.Fill }, Opacity=opening ? 1 : 0
                };
                Canvas.SetLeft(detail,bounds.X); Canvas.SetTop(detail,bounds.Y);
                FolderMorphLayer.Children.Add(detail);
                _thumbnailDetails.Add(detail);
            }
        }

        private void AnimateMovingIcons(bool opening, double ms, IEasingFunction easing)
        {
            foreach (var detail in _thumbnailDetails)
                detail.BeginAnimation(UIElement.OpacityProperty, new DoubleAnimation(detail.Opacity, opening ? 0 : 1,
                    TimeSpan.FromMilliseconds(ms * .35))
                    { BeginTime=TimeSpan.FromMilliseconds(opening ? 0 : ms * .65), EasingFunction=easing });
            foreach (var icon in _movingIcons)
            {
                var rect = opening ? icon.Large : icon.Small;
                AnimateValue(icon.Glyph, FrameworkElement.WidthProperty, rect.Width, ms, easing);
                AnimateValue(icon.Glyph, FrameworkElement.HeightProperty, rect.Height, ms, easing);
                icon.Glyph.BeginAnimation(Border.PaddingProperty, new ThicknessAnimation(icon.Glyph.Padding,
                    opening ? icon.OriginalPadding : icon.SmallPadding, TimeSpan.FromMilliseconds(ms)) { EasingFunction=easing });
                icon.Glyph.BeginAnimation(Border.CornerRadiusProperty, new MorphRadiusAnimation(icon.Glyph.CornerRadius,
                    opening ? icon.OriginalRadius : icon.SmallRadius, easing, ms));
                AnimateValue(icon.Position, TranslateTransform.XProperty, rect.X, ms, easing);
                AnimateValue(icon.Position, TranslateTransform.YProperty, rect.Y, ms, easing);
            }
            foreach (var scale in _labelScales)
            {
                AnimateValue(scale, ScaleTransform.ScaleXProperty, opening ? 1 : 0, ms, easing);
                AnimateValue(scale, ScaleTransform.ScaleYProperty, opening ? 1 : 0, ms, easing);
            }
            if (_morphClip != null)
            {
                var rect = opening ? new Rect(FolderCard.Margin.Left, FolderCard.Margin.Top, FolderCard.Width, FolderCard.Height) : GetFolderOrigin();
                var current = _morphClip.Rect;
                _morphClip.BeginAnimation(RectangleGeometry.RectProperty, null);
                _morphClip.Rect = current;
                _morphClip.BeginAnimation(RectangleGeometry.RectProperty,
                    new RectAnimation(current, rect, TimeSpan.FromMilliseconds(ms)) { EasingFunction = easing });
            }
        }

        private sealed class MorphRadiusAnimation : AnimationTimeline
        {
            private readonly CornerRadius _from, _to;
            private readonly IEasingFunction _easing;
            public MorphRadiusAnimation(CornerRadius from, CornerRadius to, IEasingFunction easing, double ms)
            { _from=from; _to=to; _easing=easing; Duration=TimeSpan.FromMilliseconds(ms); }
            public override Type TargetPropertyType => typeof(CornerRadius);
            protected override Freezable CreateInstanceCore() => new MorphRadiusAnimation(_from,_to,_easing,Duration.TimeSpan.TotalMilliseconds);
            public override object GetCurrentValue(object origin, object destination, AnimationClock clock)
            {
                double p=clock.CurrentProgress ?? 0; p=_easing?.Ease(p) ?? p;
                double Mix(double a,double b)=>a+(b-a)*p;
                return new CornerRadius(Mix(_from.TopLeft,_to.TopLeft),Mix(_from.TopRight,_to.TopRight),
                    Mix(_from.BottomRight,_to.BottomRight),Mix(_from.BottomLeft,_to.BottomLeft));
            }
        }

        private void RestoreMovingIcons()
        {
            foreach (var icon in _movingIcons)
            {
                FolderMorphLayer.Children.Remove(icon.Glyph);
                icon.Glyph.BeginAnimation(FrameworkElement.WidthProperty, null);
                icon.Glyph.BeginAnimation(FrameworkElement.HeightProperty, null);
                icon.Glyph.BeginAnimation(Border.PaddingProperty, null);
                icon.Glyph.BeginAnimation(Border.CornerRadiusProperty, null);
                icon.Glyph.SetCurrentValue(FrameworkElement.WidthProperty, icon.OriginalWidth);
                icon.Glyph.SetCurrentValue(FrameworkElement.HeightProperty, icon.OriginalHeight);
                icon.Glyph.Padding = icon.OriginalPadding;
                icon.Glyph.CornerRadius = icon.OriginalRadius;
                icon.Glyph.RenderTransform = Transform.Identity;
                icon.Glyph.RenderTransformOrigin=icon.OriginalOrigin;
                icon.Glyph.Opacity = 1;
                int index = icon.Parent.Children.IndexOf(icon.Placeholder);
                if (index >= 0)
                {
                    icon.Parent.Children.RemoveAt(index);
                    icon.Parent.Children.Insert(index, icon.Glyph);
                    icon.Glyph.ClearValue(FrameworkElement.DataContextProperty);
                    IconHoverMotion.SetEnabled(icon.Glyph,icon.HoverEnabled);
                }
            }
            _movingIcons.Clear();
            foreach (var detail in _thumbnailDetails) FolderMorphLayer.Children.Remove(detail);
            _thumbnailDetails.Clear();
            _labelScales.Clear();
            FolderMorphLayer.Clip = null;
            _morphClip = null;
        }

        private void OpenFolder(AppFolder folder)
        {
            folder.LastOpenedAt = DateTimeOffset.UtcNow;
            ConfigService.Save(_app.Config);
            if (IsFolderOpen) HideFolderNow();
            _openFolder = folder;
            _openFolderContainer = IconGrid.ItemContainerGenerator.ContainerFromItem(folder) as FrameworkElement;
            FolderTitle.Text = folder.Name;
            FolderTitle.FontSize = 17;
            FolderTitle.Opacity = 1;
            FolderNameBottom.Opacity = FolderBadge.Opacity = 0;
            FolderRenameBox.Visibility = Visibility.Collapsed;
            FolderItems.ItemsSource = folder.Items;
            _currentCols = Math.Clamp((int)Math.Ceiling(Math.Sqrt(folder.Items.Count)), 2, 6);
            SetFolderGridPanel(_currentCols);
            SetIconSize(78, 96, 4, 50, 15, 11);
            int rows = Math.Max(1, (int)Math.Ceiling(folder.Items.Count / (double)_currentCols));
            FolderCard.Width = Math.Max(220, _currentCols * 86 + 38);
            FolderCard.Height = Math.Min(428, 70 + rows * 104);
            FolderCard.Padding = new Thickness(18, 16, 18, 18);
            FolderCard.CornerRadius = new CornerRadius(22);
            FolderCard.BorderThickness = new Thickness(1);
            FolderCard.Margin = new Thickness((Root.ActualWidth - FolderCard.Width) / 2,
                (Root.ActualHeight - FolderCard.Height) / 2, 0, 0);
            FolderScroll.Margin = new Thickness(0, 34, 0, 0);
            FolderScroll.VerticalScrollBarVisibility = ScrollBarVisibility.Auto;
            FolderScroll.ScrollToTop();
            var transforms = new TransformGroup();
            transforms.Children.Add(_folderScale);
            transforms.Children.Add(_folderTranslation);
            FolderCard.RenderTransform = transforms;
            _folderOrigin = GetFolderOrigin();
            SetMotion(_folderOrigin);
            FolderSurface.BeginAnimation(UIElement.OpacityProperty,null); FolderSurface.Opacity=0;
            FolderCard.Opacity = 1;
            FolderBackdrop.Opacity = 0;
            FolderOverlay.Visibility = Visibility.Visible;
            FolderOverlay.IsHitTestVisible = true;
            FolderCard.IsHitTestVisible = false;
            Root.UpdateLayout(); // Generate the previously collapsed content before moving its glyphs.
            FolderItems.ApplyTemplate();
            FolderOverlay.Measure(new Size(Root.ActualWidth, Root.ActualHeight));
            FolderOverlay.Arrange(new Rect(0, 0, Root.ActualWidth, Root.ActualHeight));
            FolderItems.UpdateLayout();
            if (_openFolderContainer != null)
            {
                _openFolderContainer.Opacity = 0;
                _openFolderContainer.IsHitTestVisible = false;
            }
            PrepareMovingIcons(true);
            AnimateFolder(true);
        }

        private Rect GetFolderOrigin()
        {
            var body = FindInContainer(_openFolderContainer, "FBody");
            if (body != null && body.IsLoaded && body.ActualWidth > 0 && body.ActualHeight > 0)
            {
                try { return new Rect(body.TranslatePoint(new Point(), Root), body.RenderSize); }
                catch (InvalidOperationException) { }
            }
            return _folderOrigin.Width > 0 ? _folderOrigin :
                new Rect(FolderCard.Margin.Left, FolderCard.Margin.Top, 92, 112);
        }

        private void SetMotion(Rect rect)
        {
            _folderScale.ScaleX = rect.Width / FolderCard.Width;
            _folderScale.ScaleY = rect.Height / FolderCard.Height;
            _folderTranslation.X = rect.X - FolderCard.Margin.Left;
            _folderTranslation.Y = rect.Y - FolderCard.Margin.Top;
        }

        private void AnimateFolder(bool opening)
        {
            int version = ++_folderTransitionVersion;
            _folderClosing = !opening;
            double ms = MotionService.Duration(_app.Config, opening ? 380 : 290);
            var target = opening
                ? new Rect(FolderCard.Margin.Left, FolderCard.Margin.Top, FolderCard.Width, FolderCard.Height)
                : GetFolderOrigin();
            if (ms == 0)
            {
                SettleFolderForDrop();
                FolderBackdrop.BeginAnimation(UIElement.OpacityProperty, null);
                FolderBackdrop.Opacity = opening ? 1 : 0;
                if (opening) CacheFolderGridGeometry(); else FinishCloseFolder();
                return;
            }
            var easing = MotionService.Easing(_app.Config);
            AnimateValue(_folderScale, ScaleTransform.ScaleXProperty, target.Width / FolderCard.Width, ms, easing);
            AnimateValue(_folderScale, ScaleTransform.ScaleYProperty, target.Height / FolderCard.Height, ms, easing);
            AnimateValue(_folderTranslation, TranslateTransform.XProperty, target.X - FolderCard.Margin.Left, ms, easing);

            AnimateMovingIcons(opening, ms, easing);
            AnimateValue(FolderSurface, UIElement.OpacityProperty, opening ? 1 : 0, ms, easing);
            AnimateValue(FolderBackdrop, UIElement.OpacityProperty, opening ? 1 : 0, ms, easing);
            AnimateValue(_folderTranslation, TranslateTransform.YProperty, target.Y - FolderCard.Margin.Top, ms, easing, () =>
            {
                if (version != _folderTransitionVersion) return;
                if (opening)
                {
                    RestoreMovingIcons();
                    FolderCard.IsHitTestVisible = true;
                    CacheFolderGridGeometry();
                }
                else FinishCloseFolder();
            });
        }

        private static void AnimateValue(DependencyObject target, DependencyProperty property, double value,
            double ms, IEasingFunction easing, Action completed = null)
        {
            double current = (double)target.GetValue(property);
            if (target is UIElement element) element.BeginAnimation(property, null);
            else ((Animatable)target).BeginAnimation(property, null);
            target.SetValue(property, current);
            var animation = new DoubleAnimation(current, value, TimeSpan.FromMilliseconds(ms))
            { EasingFunction = easing, FillBehavior = FillBehavior.HoldEnd };
            if (completed != null) animation.Completed += (_, _) => completed();
            if (target is UIElement visual) visual.BeginAnimation(property, animation, HandoffBehavior.SnapshotAndReplace);
            else ((Animatable)target).BeginAnimation(property, animation, HandoffBehavior.SnapshotAndReplace);
        }

        private void CloseFolderWithAnim(Action done = null)
        {
            if (!IsFolderOpen || _openFolder == null) { done?.Invoke(); return; }
            _closeDone += done;
            if (_folderClosing) return;
            if (FolderCard.IsHitTestVisible)
            {
                _openFolder.RefreshThumb();
                _openFolderContainer?.UpdateLayout();
                PrepareMovingIcons(false);
            }
            FolderCard.IsHitTestVisible = false;
            AnimateFolder(false);
        }

        private void FinishCloseFolder() => HideFolderNow();

        private void SettleFolderForDrop()
        {
            ++_folderTransitionVersion;
            _folderScale.BeginAnimation(ScaleTransform.ScaleXProperty, null);
            _folderScale.BeginAnimation(ScaleTransform.ScaleYProperty, null);
            _folderTranslation.BeginAnimation(TranslateTransform.XProperty, null);
            _folderTranslation.BeginAnimation(TranslateTransform.YProperty, null);
            _folderScale.ScaleX = _folderScale.ScaleY = 1;
            _folderTranslation.X = _folderTranslation.Y = 0;
            foreach (var scale in _labelScales)
            {
                scale.BeginAnimation(ScaleTransform.ScaleXProperty, null);
                scale.BeginAnimation(ScaleTransform.ScaleYProperty, null);
                scale.ScaleX = scale.ScaleY = 1;
            }
            RestoreMovingIcons();
            FolderSurface.BeginAnimation(UIElement.OpacityProperty,null); FolderSurface.Opacity=1;
            FolderCard.IsHitTestVisible = true;
        }

        private void HideFolderNow()
        {
            ++_folderTransitionVersion;
            _folderClosing = false;
            _folderScale.BeginAnimation(ScaleTransform.ScaleXProperty, null);
            _folderScale.BeginAnimation(ScaleTransform.ScaleYProperty, null);
            _folderTranslation.BeginAnimation(TranslateTransform.XProperty, null);
            _folderTranslation.BeginAnimation(TranslateTransform.YProperty, null);
            FolderCard.BeginAnimation(UIElement.OpacityProperty, null);
            RestoreMovingIcons();
            FolderBackdrop.BeginAnimation(UIElement.OpacityProperty, null);
            FolderOverlay.Visibility = Visibility.Collapsed;
            FolderOverlay.IsHitTestVisible = false;

            if (_openFolderContainer != null)
            {
                _openFolderContainer.Opacity = 1;
                _openFolderContainer.IsHitTestVisible = true;
            }
            _openFolder = null;
            _openFolderContainer = null;
            ApplyTileIconSizes();
            Action done = _closeDone;
            _closeDone = null;
            done?.Invoke();
        }

        private void FolderOverlay_MouseDown(object sender, MouseButtonEventArgs e)
        {
            if (!IsFolderOpen) return;
            var point = e.GetPosition(FolderCard);
            if (!new Rect(FolderCard.RenderSize).Contains(point))
            {
                CloseFolderWithAnim();
                e.Handled = true;
            }
        }
private void CacheFolderGridGeometry()
		{
			if (_openFolder == null)
			{
				return;
			}
			_folderContainers = new Dictionary<AppItem, FrameworkElement>();
			_folderLayoutIdx = new Dictionary<AppItem, int>();
			for (int ci = 0; ci < _openFolder.Items.Count; ci++)
			{
				if (_openFolder.Items[ci] is AppItem ai &&
					FolderItems.ItemContainerGenerator.ContainerFromItem(ai) is FrameworkElement cf)
				{
					_folderContainers[ai] = cf;
					_folderLayoutIdx[ai] = FolderItems.ItemContainerGenerator.IndexFromContainer(cf);
				}
			}
			_folderCellW = 86.0;
			_folderCellH = 110.0;
			if (FolderItems.ItemContainerGenerator.ContainerFromIndex(0) is FrameworkElement f0c && f0c.ActualWidth > 0.0)
			{
				_folderCellW = f0c.ActualWidth;
				_folderCellH = f0c.ActualHeight;
				_folderGridOrigin = f0c.TranslatePoint(new System.Windows.Point(0.0, 0.0), FolderItems);
			}
		}

    }
}
