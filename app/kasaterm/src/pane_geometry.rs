use kasa_pty::{Divider, SplitDir};

use crate::theme::{PANE_CARD_BORDER, PANE_CARD_GAP};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct PaneRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl PaneRect {
    fn from_edges(x: f32, y: f32, right: f32, bottom: f32) -> Self {
        Self {
            x,
            y,
            w: (right - x).max(0.0),
            h: (bottom - y).max(0.0),
        }
    }

    pub fn tuple(self) -> (f32, f32, f32, f32) {
        (self.x, self.y, self.w, self.h)
    }

    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }

    pub fn contains_rounded(self, x: f32, y: f32, radius: f32) -> bool {
        if !self.contains(x, y) {
            return false;
        }
        let r = radius.min(self.w / 2.0).min(self.h / 2.0);
        let dx = (x - self.x - self.w / 2.0).abs() - (self.w / 2.0 - r);
        let dy = (y - self.y - self.h / 2.0).abs() - (self.h / 2.0 - r);
        dx.max(0.0).hypot(dy.max(0.0)) <= r
    }

    pub fn header(self, height: f32) -> Self {
        let b = PANE_CARD_BORDER;
        Self {
            x: self.x + b,
            y: self.y + b,
            w: (self.w - 2.0 * b).max(0.0),
            h: height.min((self.h - 2.0 * b).max(0.0)),
        }
    }

    pub fn body(self, header_height: f32, padding: (f32, f32), radius: f32) -> Self {
        let header = self.header(header_height);
        // A rectangle inset along the 45° diagonal clears the rounded edge
        // even when a terminal sets both padding preferences to zero.
        let inner_radius = (radius.min(self.w / 2.0).min(self.h / 2.0) - PANE_CARD_BORDER).max(0.0);
        let corner = inner_radius * (1.0 - std::f32::consts::FRAC_1_SQRT_2);
        let x = padding.0.max(corner);
        let y = padding.1.max(corner);
        Self::from_edges(
            header.x + x,
            header.y + (header.h + padding.1).max(y),
            header.x + header.w - x,
            self.y + self.h - PANE_CARD_BORDER - y,
        )
    }

    pub fn grid(self, cell: (f32, f32), zoom: f32) -> (u16, u16) {
        (
            (self.w / (cell.0 * zoom)).floor() as u16,
            (self.h / (cell.1 * zoom)).floor() as u16,
        )
    }

    pub fn cell_at(self, point: (f32, f32), cell: (f32, f32), zoom: f32) -> (u16, u16) {
        let index =
            |offset: f32, step: f32| (offset / (step * zoom).max(f32::EPSILON)).floor() as u16;
        (
            index(point.0 - self.x, cell.0),
            index(point.1 - self.y, cell.1),
        )
    }
}

#[derive(Clone, Copy)]
pub(crate) struct PaneArea {
    rect: PaneRect,
    cell: (f32, f32),
    scale: f32,
}

impl PaneArea {
    pub fn new(edges: (f32, f32, f32, f32), cell: (f32, f32), scale: f32) -> Self {
        let (x, y, right, bottom) = edges;
        let snap = |value: f32| (value * scale).round() / scale;
        let gap = PANE_CARD_GAP;
        Self {
            rect: PaneRect::from_edges(
                snap(x + gap),
                snap(y + gap),
                snap(right - gap),
                snap(bottom - gap),
            ),
            cell,
            scale,
        }
    }

    pub fn bounds(self) -> PaneRect {
        self.rect
    }

    pub fn size(self) -> (f32, f32) {
        (self.rect.w, self.rect.h)
    }

    fn axes(self, grid: (u16, u16)) -> (Axis, Axis) {
        let make = |start, size: f32, step: f32, count: u16| Axis {
            start,
            end: start + size,
            step: step.min(size / f32::from(count.max(1))),
            count,
            scale: self.scale,
        };
        (
            make(self.rect.x, self.rect.w, self.cell.0, grid.0),
            make(self.rect.y, self.rect.h, self.cell.1, grid.1),
        )
    }

    pub fn card(self, grid: (u16, u16), leaf: (u16, u16, u16, u16)) -> PaneRect {
        let (x, y, w, h) = leaf;
        let (horizontal, vertical) = self.axes(grid);
        let (left, right) = horizontal.card_span(x, w);
        let (top, bottom) = vertical.card_span(y, h);
        PaneRect::from_edges(left, top, right, bottom)
    }

    pub fn divider_hit(self, grid: (u16, u16), divider: &Divider, point: (f32, f32)) -> bool {
        let (horizontal, vertical) = self.axes(grid);
        let (across, along, cross, parallel) = match divider.dir {
            SplitDir::Horizontal => (horizontal, vertical, point.0, point.1),
            SplitDir::Vertical => (vertical, horizontal, point.1, point.0),
        };
        let (start, end) = along.card_span(divider.span_start, divider.span_len);
        let (lo, hi) = across.gap_at(divider.edge);
        start <= parallel && parallel < end && lo <= cross && cross < hi
    }

    pub fn divider_position(self, grid: (u16, u16), dir: SplitDir, point: (f32, f32)) -> u16 {
        let (horizontal, vertical) = self.axes(grid);
        let (axis, px) = match dir {
            SplitDir::Horizontal => (horizontal, point.0),
            SplitDir::Vertical => (vertical, point.1),
        };
        ((px - axis.start) / axis.step.max(f32::EPSILON))
            .round()
            .clamp(0.0, f32::from(axis.count)) as u16
    }
}

#[derive(Clone, Copy)]
struct Axis {
    start: f32,
    end: f32,
    step: f32,
    count: u16,
    scale: f32,
}

impl Axis {
    fn gap_at(self, edge: u16) -> (f32, f32) {
        if edge == 0 {
            return (self.start, self.start);
        }
        if edge >= self.count {
            return (self.end, self.end);
        }
        let center = self.start + f32::from(edge) * self.step;
        let half_gap = PANE_CARD_GAP / 2.0;
        let snap =
            |value: f32| ((value * self.scale).round() / self.scale).clamp(self.start, self.end);
        (snap(center - half_gap), snap(center + half_gap))
    }

    fn card_span(self, start: u16, size: u16) -> (f32, f32) {
        (
            self.gap_at(start).1,
            self.gap_at(start.saturating_add(size)).0,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CELL: (f32, f32) = (7.0, 17.5);
    const GRID: (u16, u16) = (112, 38);

    fn workspace(scale: f32) -> PaneArea {
        PaneArea::new((240.0, 36.0, 1037.0, 717.0), CELL, scale)
    }

    #[test]
    fn three_cards_share_six_pixel_gutters_with_chrome_and_each_other() {
        let area = workspace(2.0);
        let left = area.card(GRID, (0, 0, 56, 38));
        let top = area.card(GRID, (56, 0, 56, 19));
        let bottom = area.card(GRID, (56, 19, 56, 19));
        assert_eq!(left.tuple(), (246.0, 42.0, 389.0, 669.0));
        assert_eq!(top.tuple(), (641.0, 42.0, 390.0, 329.5));
        assert_eq!(bottom.tuple(), (641.0, 377.5, 390.0, 333.5));
        assert!(!left.contains_rounded(246.0, 42.0, 10.0));

        let divider = Divider {
            path: vec![1],
            dir: SplitDir::Vertical,
            edge: 19,
            span_start: 56,
            span_len: 56,
        };
        assert!(area.divider_hit(GRID, &divider, (840.0, 374.0)));
        assert!(!area.divider_hit(GRID, &divider, (634.0, 374.0)));
        assert!(!area.divider_hit(GRID, &divider, (840.0, 378.0)));
        assert_eq!(
            area.divider_position(GRID, SplitDir::Vertical, (840.0, 374.0)),
            19
        );

        let zoomed = area.card(GRID, (0, 0, GRID.0, GRID.1));
        assert_eq!(zoomed.tuple(), (246.0, 42.0, 785.0, 669.0));
    }

    #[test]
    fn rendered_body_and_pty_cells_share_an_origin_with_and_without_a_header() {
        let card = workspace(2.0).card(GRID, (56, 19, 56, 19));
        let header = card.header(34.0);
        assert_eq!(header.tuple(), (642.0, 378.5, 388.0, 34.0));
        assert!(!card.header(0.0).contains(700.0, 378.5));
        assert!(header.contains(700.0, 412.0));
        assert!(!header.contains(700.0, 412.5));

        let body = card.body(34.0, (6.0, 0.0), 10.0);
        assert_eq!((body.x, body.y), (648.0, 412.5));
        assert_eq!(body.grid(CELL, 1.0), (53, 16));
        for zoom in [0.8, 1.0, 1.5] {
            let (cols, rows) = body.grid(CELL, zoom);
            let last = (
                body.x + (f32::from(cols) - 0.5) * CELL.0 * zoom,
                body.y + (f32::from(rows) - 0.5) * CELL.1 * zoom,
            );
            assert!(body.contains(last.0, last.1));
            assert_eq!(body.cell_at(last, CELL, zoom), (cols - 1, rows - 1));
        }
        let body = card.body(0.0, (0.0, 0.0), 10.0);
        assert!(card.contains_rounded(body.x, body.y, 10.0));
        assert_eq!(body.cell_at((body.x, body.y), CELL, 1.0), (0, 0));
    }

    #[test]
    fn edge_card_can_gain_a_pty_column_before_the_base_grid_changes() {
        let cols = |width| {
            let area = PaneArea::new((0.0, 0.0, width, 300.0), CELL, 2.0);
            let grid = ((area.size().0 / CELL.0).floor() as u16, 16);
            let body = area
                .card(grid, (0, 0, grid.0, grid.1))
                .body(0.0, (3.0, 0.0), 0.0);
            (grid.0, body.grid(CELL, 1.0).0)
        };
        assert_eq!(cols(712.0), (100, 98));
        assert_eq!(cols(715.0), (100, 99));
    }

    #[test]
    fn card_edges_snap_to_device_pixels_at_fractional_scale() {
        let area = workspace(1.5);
        let left = area.card(GRID, (0, 0, 56, 38));
        let right = area.card(GRID, (56, 0, 56, 38));
        for edge in [left.x, left.y, left.x + left.w, right.x, right.x + right.w] {
            assert!((edge * 1.5 - (edge * 1.5).round()).abs() < 0.001);
        }
        assert!((right.x - left.x - left.w - 6.0).abs() < 0.001);
    }
}
