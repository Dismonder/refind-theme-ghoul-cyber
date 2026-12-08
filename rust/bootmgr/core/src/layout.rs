//! Layout: a centered row of big icons with a smaller tool row under it and the
//! selection frame centered on the selected tile. Rows wider than the screen
//! scroll with the selection; the compositor clips whatever sticks out.

use crate::menu::Row;
use alloc::vec::Vec;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct Params {
    pub screen: (u32, u32),
    pub big: u32,
    pub small: u32,
    /// Size of the selection images (they overhang the tile on every side).
    pub sel_big: (u32, u32),
    pub sel_small: (u32, u32),
    pub n_entries: usize,
    pub n_tools: usize,
    pub selected: Option<(Row, usize)>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Layout {
    pub entries: Vec<Rect>,
    pub tools: Vec<Rect>,
    /// Selection frame, drawn behind the selected tile.
    pub frame: Option<Rect>,
}

impl Rect {
    /// Smallest rectangle containing both.
    pub fn union(self, o: Rect) -> Rect {
        let x0 = self.x.min(o.x);
        let y0 = self.y.min(o.y);
        let x1 = (i64::from(self.x) + i64::from(self.w)).max(i64::from(o.x) + i64::from(o.w));
        let y1 = (i64::from(self.y) + i64::from(self.h)).max(i64::from(o.y) + i64::from(o.h));
        Rect {
            x: x0,
            y: y0,
            w: (x1 - i64::from(x0)) as u32,
            h: (y1 - i64::from(y0)) as u32,
        }
    }

    /// Overlap of both, `None` when they do not touch.
    pub fn intersect(self, o: Rect) -> Option<Rect> {
        let x0 = i64::from(self.x).max(i64::from(o.x));
        let y0 = i64::from(self.y).max(i64::from(o.y));
        let x1 = (i64::from(self.x) + i64::from(self.w)).min(i64::from(o.x) + i64::from(o.w));
        let y1 = (i64::from(self.y) + i64::from(self.h)).min(i64::from(o.y) + i64::from(o.h));
        (x1 > x0 && y1 > y0).then(|| Rect {
            x: x0 as i32,
            y: y0 as i32,
            w: (x1 - x0) as u32,
            h: (y1 - y0) as u32,
        })
    }
}

fn centered(outer: u32, inner: u32) -> i32 {
    (i64::from(outer) - i64::from(inner)).div_euclid(2) as i32
}

/// Positions `n` square tiles of `size` with `gap` between them.
fn row(n: usize, size: u32, gap: u32, y: i32, screen_w: u32, selected: Option<usize>) -> Vec<Rect> {
    let total = (n as u64 * u64::from(size) + n.saturating_sub(1) as u64 * u64::from(gap))
        .min(i32::MAX as u64) as u32;
    let mut x0 = centered(screen_w, total);
    if total > screen_w
        && let Some(i) = selected
    {
        // Too wide: keep the selected tile centered.
        let sel_x = i as i64 * i64::from(size + gap);
        x0 = centered(screen_w, size) - sel_x as i32;
    }
    (0..n)
        .map(|i| Rect {
            x: x0 + (i as u32 * (size + gap)) as i32,
            y,
            w: size,
            h: size,
        })
        .collect()
}

pub fn compute(p: &Params) -> Layout {
    let big_gap = p.big / 8;
    let small_gap = p.small / 8;
    let tools_gap = if p.n_tools > 0 { p.big / 8 } else { 0 };
    let block = if p.n_entries == 0 {
        if p.n_tools > 0 { p.small } else { 0 }
    } else {
        p.big
            + if p.n_tools > 0 {
                tools_gap + p.small
            } else {
                0
            }
    };
    let y0 = centered(p.screen.1, block);
    let sel = |r: Row| p.selected.filter(|s| s.0 == r).map(|s| s.1);

    let entries_h = if p.n_entries > 0 { p.big } else { 0 };
    let entries_y = y0;
    let tools_y = y0 + entries_h as i32 + if p.n_entries > 0 { tools_gap as i32 } else { 0 };
    let entries = row(
        p.n_entries,
        p.big,
        big_gap,
        entries_y,
        p.screen.0,
        sel(Row::Entries),
    );
    let tools = row(
        p.n_tools,
        p.small,
        small_gap,
        tools_y,
        p.screen.0,
        sel(Row::Tools),
    );

    let frame = p.selected.and_then(|(r, i)| {
        let (tile, (fw, fh)) = match r {
            Row::Entries => (entries.get(i)?, p.sel_big),
            Row::Tools => (tools.get(i)?, p.sel_small),
        };
        Some(Rect {
            x: tile.x + centered(tile.w, fw),
            y: tile.y + centered(tile.h, fh),
            w: fw,
            h: fh,
        })
    });
    Layout {
        entries,
        tools,
        frame,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(
        screen: (u32, u32),
        n_entries: usize,
        n_tools: usize,
        sel: Option<(Row, usize)>,
    ) -> Params {
        Params {
            screen,
            big: 768,
            small: 240,
            sel_big: (864, 864),
            sel_small: (270, 270),
            n_entries,
            n_tools,
            selected: sel,
        }
    }

    #[test]
    fn three_big_icons_are_centered_with_tools_below() {
        let l = compute(&p((3840, 2160), 3, 3, Some((Row::Entries, 1))));
        assert_eq!(l.entries.len(), 3);
        // 3*768 + 2*96 = 2496 -> x0 = 672, symmetric around the screen center.
        assert_eq!(l.entries[0].x, 672);
        assert_eq!(l.entries[2].x + 768, 3840 - 672);
        // Block height 768 + 96 + 240 = 1104 -> y0 = 528.
        assert_eq!(l.entries[0].y, 528);
        assert_eq!(l.tools[0].y, 528 + 768 + 96);
        let mid = |r: &Rect| r.x + r.w as i32 / 2;
        assert_eq!(
            mid(&l.tools[1]),
            1920,
            "middle of 3 tools is the screen center"
        );
        assert!(l.tools[0].y >= l.entries[0].y + 768);
    }

    #[test]
    fn frame_is_centered_on_the_selected_tile() {
        let l = compute(&p((3840, 2160), 3, 3, Some((Row::Entries, 1))));
        let f = l.frame.unwrap();
        let t = l.entries[1];
        assert_eq!((f.x, f.y, f.w, f.h), (t.x - 48, t.y - 48, 864, 864));
        let lt = compute(&p((3840, 2160), 3, 3, Some((Row::Tools, 2))));
        let f = lt.frame.unwrap();
        assert_eq!((f.x, f.w), (lt.tools[2].x - 15, 270));
        assert!(compute(&p((3840, 2160), 0, 0, None)).frame.is_none());
    }

    #[test]
    fn wide_row_scrolls_with_selection_and_clips() {
        let first = compute(&p((1920, 1080), 6, 0, Some((Row::Entries, 0))));
        let last = compute(&p((1920, 1080), 6, 0, Some((Row::Entries, 5))));
        for l in [&first, &last] {
            let f = l.frame.unwrap();
            assert_eq!(f.x + 432, 960, "selected tile centered on screen");
        }
        assert!(first.entries[5].x > 1920, "right side is off screen");
        assert!(last.entries[0].x + 768 < 0, "left side is off screen");
        assert_eq!(first.entries[1].x - first.entries[0].x, 768 + 96);
    }

    #[test]
    fn rect_union_and_intersect() {
        let a = Rect {
            x: 0,
            y: 0,
            w: 10,
            h: 10,
        };
        let b = Rect {
            x: 5,
            y: -5,
            w: 10,
            h: 10,
        };
        assert_eq!(
            a.union(b),
            Rect {
                x: 0,
                y: -5,
                w: 15,
                h: 15
            }
        );
        assert_eq!(
            a.intersect(b),
            Some(Rect {
                x: 5,
                y: 0,
                w: 5,
                h: 5
            })
        );
        assert_eq!(
            a.intersect(Rect {
                x: 10,
                y: 0,
                w: 3,
                h: 3
            }),
            None,
            "touching edges do not overlap"
        );
    }

    #[test]
    fn empty_and_tools_only() {
        let e = compute(&p((800, 600), 0, 0, None));
        assert!(e.entries.is_empty() && e.tools.is_empty());
        let t = compute(&p((800, 600), 0, 2, Some((Row::Tools, 0))));
        assert_eq!(t.tools[0].y, (600 - 240) / 2);
    }
}
