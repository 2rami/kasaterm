use super::*;
use kasa_bridge::screen::Color;
use std::ops::Range;

pub(crate) struct ClawdHeader {
    pub(crate) anchor: (isize, usize),
    rows: Range<usize>,
    cols: Range<usize>,
}

impl ClawdHeader {
    fn new(row: usize, col: usize, bounds: Range<usize>, cols: Range<usize>) -> Self {
        Self {
            anchor: (row as isize, col),
            rows: row.saturating_sub(1).max(bounds.start)..(row + CLAWD_ROWS).min(bounds.end),
            cols,
        }
    }

    fn has_art(&self, rows: &[Vec<GridCell>]) -> bool {
        rows[self.rows.clone()].iter().any(|row| {
            row.iter().skip(self.cols.start).take(self.cols.len()).any(is_clawd_ink)
        })
    }

    pub(crate) fn overlaps_art(&self, (row, col): (isize, usize)) -> bool {
        row < self.rows.end as isize && row + CLAWD_ROWS as isize > self.rows.start as isize
            && col < self.cols.end && col + CLAWD_COLS > self.cols.start
    }

    pub(crate) fn erase_art(&self, rows: &mut [Vec<GridCell>]) {
        for row in &mut rows[self.rows.clone()] {
            for cell in row.iter_mut().skip(self.cols.start).take(self.cols.len()) {
                if is_clawd_ink(cell) {
                    *cell = GridCell::blank();
                }
            }
        }
    }
}

fn is_clawd_ink(cell: &GridCell) -> bool {
    is_block(cell.ch)
        && matches!(cell.fg, Color::Rgb(215 | 217, 119, 87) | Color::Rgb(235, 159, 127))
}

fn is_block(ch: char) -> bool {
    matches!(ch, '\u{2580}'..='\u{259f}')
}

fn title_col(row: &[GridCell]) -> Option<usize> {
    const TITLE: &str = "Claude Code v";
    row.windows(TITLE.len() + 1).position(|window| {
        window[0].ch == 'C'
            && window.iter().zip(TITLE.chars()).all(|(cell, ch)| cell.ch == ch)
            && window[TITLE.len()].ch.is_ascii_digit()
    })
}

fn boxed_clawd_header(
    rows: &[Vec<GridCell>],
    top: usize,
    left: usize,
    right: usize,
) -> Option<ClawdHeader> {
    const WELCOME: &str = "Welcome back ";
    let row = &rows[top];
    title_col(row.get(left + 1..right)?)?;
    let greeting = rows.get(top + 1)?.get(left + 1..right)?;
    let start = greeting.windows(WELCOME.len()).position(|window| {
        window.iter().zip(WELCOME.chars()).all(|(cell, ch)| cell.ch == ch)
    })?;
    let end = start + WELCOME.len() + greeting[start + WELCOME.len()..]
        .iter().take_while(|cell| cell.ch != '│').position(|cell| cell.ch == '!')? + 1;
    let right = greeting[end..].iter().position(|cell| cell.ch == '│')
        .map_or(right, |offset| left + 1 + end + offset);
    let col = (left + 1 + (start + end).saturating_sub(CLAWD_COLS) / 2).max(left + 1);
    let art_row = top + 3;
    let bottom = (art_row - 1..rows.len()).find(|&r| {
        rows[r].get(left).is_none_or(|cell| cell.ch != '│')
    }).unwrap_or(rows.len());
    (col + CLAWD_COLS <= right && art_row < bottom).then(|| {
        ClawdHeader::new(art_row, col, top + 1..bottom, left + 1..right)
    })
}

pub(super) fn boxed_clawd_has_entrance(
    rows: &[Vec<GridCell>], top: usize, left: usize, right: usize,
) -> bool {
    boxed_clawd_header(rows, top, left, right).is_some_and(|header| header.has_art(rows))
}

pub(crate) fn find_clawd_header(rows: &[Vec<GridCell>], continuing: bool) -> Option<ClawdHeader> {
    for (r, row) in rows.iter().enumerate() {
        let Some(title) = title_col(row) else { continue };
        let first = row.iter().position(|c| !matches!(c.ch, ' ' | '\0'))?;
        let header = if matches!(row[first].ch, '╭' | '┌') {
            let right = row.iter().rposition(|c| matches!(c.ch, '╮' | '┐'));
            right.and_then(|right| boxed_clawd_header(rows, r, first, right))
        } else if title >= 11 && row[..title].iter().all(|cell| {
            matches!(cell.ch, ' ' | '\0') || is_block(cell.ch)
        }) {
            Some(ClawdHeader::new(r, title - 11, 0..rows.len(), 0..usize::MAX))
        } else {
            None
        };
        if let Some(header) = header.filter(|header| continuing || header.has_art(rows)) {
            return Some(header);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(text: &str) -> Vec<GridCell> {
        text.chars().map(|ch| GridCell {
            ch,
            fg: if ('\u{2580}'..='\u{259f}').contains(&ch) {
                Color::Rgb(215, 119, 87)
            } else {
                Color::Default
            },
            ..GridCell::blank()
        }).collect()
    }

    #[test]
    fn compact_entrance_clears_moving_art_and_preserves_title_and_body() {
        for offset in [0, 4, 34] {
            let mut rows = [
                format!("{:offset$}   ▛██▌", ""),
                "           Claude Code v2.1.346".to_owned(),
                format!("{:offset$}  ▐█▛█▜   ▄", ""),
                format!("{:offset$}  ▘▘  ▘▘", ""),
                "Body ▐▛███▜█".to_owned(),
            ].map(|text| row(&text));
            let blue = rows[2].last_mut().unwrap();
            blue.fg = Color::Rgb(80, 150, 255);
            let original = rows.clone();
            let header = find_clawd_header(&rows, false).unwrap();
            assert_eq!(header.anchor, (1, 0));
            assert!(find_clawd_banners(&rows).is_empty());
            header.erase_art(&mut rows);
            assert!(!rows[..4].iter().flatten().any(is_clawd_ink));
            assert_eq!(rows[1], original[1]);
            assert_eq!(rows[2].last(), original[2].last());
            assert_eq!(rows[4], original[4]);
        }
    }

    #[test]
    fn boxed_entrance_uses_the_welcome_column_and_keeps_the_box() {
        let mut rows = [
            row(&format!("╭─ Claude Code v2.1.346 {}╮", "─".repeat(22))),
            row(&format!("│{:34}│{:10}│", "     Welcome back reader!", "Tips")),
            row(&format!("│{:34}│{:10}│", "  ▐████", "▐████")),
            row(&format!("│{:34}│{:10}│", " ▝█████▛", "")),
            row(&format!("│{:34}│{:10}│", "    ▝▝ ▝▝", "")),
            row(&format!("│{:34}│{:10}│", "", "")),
            row(&format!("╰{}╯", "─".repeat(45))),
        ];
        let original = rows.clone();
        let foreground = TuiForeground::capture(&rows);
        assert_eq!(foreground.prefix_end(2, rows[2].len()), rows[2].len());
        let header = find_clawd_header(&rows, false).unwrap();
        assert_eq!(header.anchor, (3, 11));
        header.erase_art(&mut rows);
        foreground.restore(&mut rows);
        assert!(!rows.iter().flat_map(|row| row.iter().take(35)).any(is_clawd_ink));
        assert_eq!(rows[2][35..], original[2][35..]);
        assert_eq!(rows[0], original[0]);
        assert_eq!(rows[1], original[1]);
        assert_eq!(rows[6], original[6]);
    }

    #[test]
    fn prose_with_a_version_and_orange_art_is_not_a_header() {
        let rows = [
            row("Example of Claude Code v2.1.346:"),
            row("  ▐█▛█▜"),
        ];
        assert!(find_clawd_header(&rows, false).is_none());
    }
}
