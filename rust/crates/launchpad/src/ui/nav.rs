use egui::{Color32, CornerRadius, Painter, Rect, Stroke, StrokeKind};

use crate::ui::style::{ResolvedStyle, with_opacity};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FocusTarget {
    SearchBox,
    ThemeButton,
    SettingsButton,
    CategoryTab(Option<String>),
    NewCategoryButton,
    GridEntry(String),
    FolderTitle,
    FolderItem(String),
    SearchResult(String),
    SearchFile(std::path::PathBuf),
}

#[derive(Debug, Clone)]
pub struct NavCandidate {
    pub target: FocusTarget,
    pub rect: Rect,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavDirection {
    Up,
    Down,
    Left,
    Right,
}

/// Pure geometric navigation selector matching C# `NavigationBehavior.Move`:
/// minimizes `forward + across * 3.0` among candidates with `forward > 1.0`.
pub fn move_focus_geometric(
    current: Option<&FocusTarget>,
    current_rect: Option<Rect>,
    candidates: &[NavCandidate],
    dir: NavDirection,
) -> Option<FocusTarget> {
    if candidates.is_empty() {
        return None;
    }
    let Some(cur_id) = current else {
        return Some(candidates[0].target.clone());
    };
    let cur_rect = current_rect.or_else(|| {
        candidates
            .iter()
            .find(|c| &c.target == cur_id)
            .map(|c| c.rect)
    });
    let Some(cur_rect) = cur_rect else {
        return Some(candidates[0].target.clone());
    };
    let origin = cur_rect.center();
    let horiz = matches!(dir, NavDirection::Left | NavDirection::Right);
    let sign = match dir {
        NavDirection::Left | NavDirection::Up => -1.0_f32,
        NavDirection::Right | NavDirection::Down => 1.0_f32,
    };

    candidates
        .iter()
        .filter(|c| &c.target != cur_id)
        .filter_map(|c| {
            let p = c.rect.center();
            let forward = sign
                * if horiz {
                    p.x - origin.x
                } else {
                    p.y - origin.y
                };
            let across = if horiz {
                (p.y - origin.y).abs()
            } else {
                (p.x - origin.x).abs()
            };
            (forward > 1.0).then_some((&c.target, forward + across * 3.0))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(t, _)| t.clone())
}

/// Grid column navigation matching C# `MainWindow.Navigation.cs:99-106`.
pub fn move_in_grid(
    index: usize,
    count: usize,
    columns: usize,
    dir: NavDirection,
) -> Option<usize> {
    if index >= count || columns == 0 {
        return None;
    }
    let next: isize = match dir {
        NavDirection::Left => index as isize - 1,
        NavDirection::Right => index as isize + 1,
        NavDirection::Up => index as isize - columns as isize,
        NavDirection::Down => index as isize + columns as isize,
    };
    if next >= 0 && (next as usize) < count {
        Some(next as usize)
    } else {
        None
    }
}

#[derive(Debug, Default)]
pub struct NavigationState {
    pub focused: Option<FocusTarget>,
    pub show_focus_ring: bool,
    pub enter_held: bool,
    pub last_rects: Vec<NavCandidate>,
    pub scroll_to_focused: bool,
}

impl NavigationState {
    pub fn clear_on_pointer(&mut self) {
        self.show_focus_ring = false;
    }

    pub fn set_focus(&mut self, target: FocusTarget, show_ring: bool, scroll: bool) {
        self.focused = Some(target);
        self.show_focus_ring = show_ring;
        if scroll {
            self.scroll_to_focused = true;
        }
    }

    pub fn rect_of(&self, target: &FocusTarget) -> Option<Rect> {
        self.last_rects
            .iter()
            .find(|c| &c.target == target)
            .map(|c| c.rect)
    }

    pub fn move_geometric(&mut self, dir: NavDirection) -> bool {
        self.show_focus_ring = true;
        let cur_rect = self.focused.as_ref().and_then(|t| self.rect_of(t));
        if let Some(next) =
            move_focus_geometric(self.focused.as_ref(), cur_rect, &self.last_rects, dir)
        {
            self.focused = Some(next);
            self.scroll_to_focused = true;
            return true;
        }
        false
    }
}

/// Paints the 2px accent-colored keyboard/gamepad focus ring matching C# `NavigationBehavior.FocusRing`.
pub fn paint_focus_ring(
    painter: &Painter,
    rect: Rect,
    radius: f32,
    style: &ResolvedStyle,
    opacity: f32,
) {
    let ring = rect.shrink(1.0);
    if ring.width() <= 0.0 || ring.height() <= 0.0 {
        return;
    }
    let color: Color32 = with_opacity(style.accent, opacity);
    painter.rect_stroke(
        ring,
        CornerRadius::same(radius.clamp(0.0, 255.0) as u8),
        Stroke::new(2.0, color),
        StrokeKind::Inside,
    );
}

#[cfg(test)]
mod tests {
    use egui::{Pos2, Vec2};

    use super::*;

    fn tile(id: &str, x: f32, y: f32) -> NavCandidate {
        NavCandidate {
            target: FocusTarget::GridEntry(id.to_string()),
            rect: Rect::from_min_size(Pos2::new(x, y), Vec2::new(82.0, 112.0)),
        }
    }

    #[test]
    fn geometric_navigation_prefers_aligned_over_closer_diagonal() {
        let candidates = vec![
            NavCandidate {
                target: FocusTarget::SearchBox,
                rect: Rect::from_min_size(Pos2::new(500.0, 12.0), Vec2::new(190.0, 32.0)),
            },
            tile("0", 20.0, 60.0),
            tile("1", 102.0, 60.0),
            tile("2", 184.0, 60.0),
            // Diagonal tile much closer in Y (slightly shifted right) vs vertically aligned row 1 below tile "0"
            tile("below_offset", 102.0, 160.0),
            tile("below_aligned", 20.0, 172.0),
        ];

        // From tile "0" pressing Right moves to tile "1".
        let right = move_focus_geometric(
            Some(&FocusTarget::GridEntry("0".into())),
            None,
            &candidates,
            NavDirection::Right,
        );
        assert_eq!(right, Some(FocusTarget::GridEntry("1".into())));

        // From tile "0" pressing Down prefers vertically aligned "below_aligned" over closer-in-Y "below_offset"
        // because Forward + Across*3 penalizes horizontal offset heavily.
        let down = move_focus_geometric(
            Some(&FocusTarget::GridEntry("0".into())),
            None,
            &candidates,
            NavDirection::Down,
        );
        assert_eq!(down, Some(FocusTarget::GridEntry("below_aligned".into())));

        // From row 0 pressing Up finds header SearchBox.
        let up = move_focus_geometric(
            Some(&FocusTarget::GridEntry("2".into())),
            None,
            &candidates,
            NavDirection::Up,
        );
        assert_eq!(up, Some(FocusTarget::SearchBox));
    }

    #[test]
    fn grid_column_navigation_checks_bounds() {
        assert_eq!(move_in_grid(0, 10, 4, NavDirection::Left), None);
        assert_eq!(move_in_grid(0, 10, 4, NavDirection::Up), None);
        assert_eq!(move_in_grid(0, 10, 4, NavDirection::Right), Some(1));
        assert_eq!(move_in_grid(0, 10, 4, NavDirection::Down), Some(4));
        assert_eq!(move_in_grid(8, 10, 4, NavDirection::Down), None);
        assert_eq!(move_in_grid(9, 10, 4, NavDirection::Right), None);
    }
}
