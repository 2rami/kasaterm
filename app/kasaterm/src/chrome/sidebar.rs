use super::Density;

#[derive(Clone, Copy, Debug)]
pub(crate) struct SidebarMetrics {
    pub width: f32,
    pub density: Density,
}

impl SidebarMetrics {
    pub(crate) fn new(width: f32) -> Self {
        Self { width, density: Density::sidebar(width) }
    }

    pub(crate) fn retained_h(self) -> f32 {
        if self.density.is_wide() { 40.0 } else { crate::SIDEBAR_ROW_H }
    }

    /// 배치도 높이 — 위아래로 쌓인 줄 수를 따른다. 칸이 하나면 한 줄 글이라 낮고, 나란한 칸은 이름 두 줄과 상태가 선다. 탭이 여럿인 칸이 있으면
    /// 줄마다 탭 줄만큼 크다.
    pub(crate) fn body_h(self, panes: usize, stacked: usize, tabbed: bool) -> f32 {
        let bar = if tabbed { crate::tab_pages::TAB_BAR } else { 0.0 };
        if panes < 2 { 48.0 + bar } else { (66.0 + bar) * stacked.max(1) as f32 }
    }

    pub(crate) fn undocked(self, count: usize) -> (usize, f32, f32, f32) {
        if count == 0 { return (1, 0.0, 0.0, 0.0); }
        let available = (self.width - 2.0 * crate::SIDEBAR_TAB_INSET - 20.0).max(0.0);
        let minimum = if self.density.is_wide() { 120.0 } else { 26.0 };
        let columns = (((available + 3.0) / (minimum + 3.0)) as usize).max(1).min(count);
        let width = ((available - 3.0 * columns.saturating_sub(1) as f32) / columns as f32).max(0.0);
        let width = if self.density.is_wide() { width } else { width.min(40.0) };
        let row_h = if self.density.is_wide() { 64.0 } else { crate::UNDOCK_STRIP_H };
        (columns, width, row_h, count.div_ceil(columns) as f32 * row_h)
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidebar_breakpoints_leave_other_columns_unchanged() {
        for (w, density) in [(104.0, Density::Icon), (124.0, Density::Compact), (168.0, Density::Full), (319.0, Density::Full),
            (320.0, Density::Wide), (480.0, Density::Spacious)] {
            assert_eq!(SidebarMetrics::new(w).density, density);
        }
        assert_eq!(Density::of(520.0, 168.0, 124.0), Density::Full);
    }

    #[test]
    fn detached_tiles_wrap_inside_the_card_and_reserve_every_row() {
        for width in [104.0, 140.0, 240.0, 320.0, 480.0, 520.0] {
            for count in 1..30 {
                let (columns, cell, row, height) = SidebarMetrics::new(width).undocked(count);
                assert!(columns as f32 * cell + columns.saturating_sub(1) as f32 * 3.0 <= width - 36.0 + 0.01);
                assert_eq!(height, count.div_ceil(columns) as f32 * row);
            }
        }
    }

    #[test]
    fn a_room_grows_by_stacked_rows_not_by_cells_side_by_side() {
        let m = SidebarMetrics::new(240.0);
        assert!(m.body_h(1, 1, false) < m.body_h(2, 1, false), "칸이 하나면 한 줄이라 낮다");
        assert_eq!(m.body_h(2, 1, false), m.body_h(3, 1, false));
        assert_eq!(m.body_h(4, 2, false), 2.0 * m.body_h(2, 1, false));
        assert_eq!(m.body_h(4, 2, true) - m.body_h(4, 2, false), 2.0 * crate::tab_pages::TAB_BAR, "줄마다 탭 줄이 들어간다");
        assert_eq!(m.body_h(2, 0, false), m.body_h(2, 1, false), "자리를 모르는 이전 버전 기기도 한 줄은 선다");
    }
}
