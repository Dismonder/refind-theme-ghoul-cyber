//! `PIL.ImageDraw.Draw` for the shapes the builder uses, ported from `Draw.c` (no anti-aliasing).
//!
//! Coordinates are passed as flat `f64` slices exactly like Pillow flattens them, and are then
//! truncated with C `(int)` casts.

use crate::image::{Error, Image, Mode, Result, getink, value_err};
use std::collections::VecDeque;
use std::f64::consts::PI;

/// An ink colour as the user writes it: one int for `L`, 3 or 4 ints for colour modes.
pub type Color<'c> = &'c [i32];

pub struct Draw<'a> {
    pub(crate) im: &'a mut Image,
}

// ---------------------------------------------------------------------------------------------
// rounding macros of Draw.c

fn round_up_f32(f: f32) -> i32 {
    if f >= 0.0 {
        ((f + 0.5f32) as f64).floor() as i32
    } else {
        -((f.abs() as f64 + 0.5).floor() as i32)
    }
}

fn round_down_f32(f: f32) -> i32 {
    if f >= 0.0 {
        ((f - 0.5f32) as f64).ceil() as i32
    } else {
        -((f.abs() as f64 - 0.5).ceil() as i32)
    }
}

fn round_up_f64(f: f64) -> i32 {
    if f >= 0.0 {
        (f + 0.5).floor() as i32
    } else {
        -((f.abs() + 0.5).floor() as i32)
    }
}

fn round_down_f64(f: f64) -> i32 {
    if f >= 0.0 {
        (f - 0.5).ceil() as i32
    } else {
        -((f.abs() - 0.5).ceil() as i32)
    }
}

// ---------------------------------------------------------------------------------------------
// primitives

#[derive(Clone, Copy, Default)]
struct Edge {
    x0: i32,
    y0: i32,
    xmin: i32,
    ymin: i32,
    xmax: i32,
    ymax: i32,
    dx: f32,
}

fn add_edge(x0: i32, y0: i32, x1: i32, y1: i32) -> Edge {
    let (xmin, xmax) = if x0 <= x1 { (x0, x1) } else { (x1, x0) };
    let (ymin, ymax) = if y0 <= y1 { (y0, y1) } else { (y1, y0) };
    let dx = if y0 == y1 {
        0.0
    } else {
        (x1 - x0) as f32 / (y1 - y0) as f32
    };
    Edge {
        x0,
        y0,
        xmin,
        ymin,
        xmax,
        ymax,
        dx,
    }
}

/// A pixel mask ("1" image) used by wide polygon outlines.
struct Mask {
    w: usize,
    data: Vec<bool>,
}

impl Image {
    fn point_ink(&mut self, x: i32, y: i32, ink: [u8; 4]) {
        if x >= 0 && (x as usize) < self.width && y >= 0 && (y as usize) < self.height {
            let b = self.mode.bands();
            let i = self.idx(x as usize, y as usize);
            self.data[i..i + b].copy_from_slice(&ink[..b]);
        }
    }

    fn hline(&mut self, mut x0: i32, y0: i32, mut x1: i32, ink: [u8; 4], mask: Option<&Mask>) {
        if y0 < 0 || y0 >= self.height as i32 {
            return;
        }
        if x0 < 0 {
            x0 = 0;
        } else if x0 >= self.width as i32 {
            return;
        }
        if x1 < 0 {
            return;
        } else if x1 >= self.width as i32 {
            x1 = self.width as i32 - 1;
        }
        let b = self.mode.bands();
        while x0 <= x1 {
            if mask.is_none_or(|m| m.data[y0 as usize * m.w + x0 as usize]) {
                let i = self.idx(x0 as usize, y0 as usize);
                self.data[i..i + b].copy_from_slice(&ink[..b]);
            }
            x0 += 1;
        }
    }

    fn line_ink(&mut self, mut x0: i32, mut y0: i32, x1: i32, y1: i32, ink: [u8; 4]) {
        let mut dx = x1 - x0;
        let xs = if dx < 0 {
            dx = -dx;
            -1
        } else {
            1
        };
        let mut dy = y1 - y0;
        let ys = if dy < 0 {
            dy = -dy;
            -1
        } else {
            1
        };
        if dx == 0 {
            for _ in 0..dy {
                self.point_ink(x0, y0, ink);
                y0 += ys;
            }
        } else if dy == 0 {
            for _ in 0..dx {
                self.point_ink(x0, y0, ink);
                x0 += xs;
            }
        } else if dx > dy {
            let n = dx;
            dy += dy;
            let mut e = dy - dx;
            dx += dx;
            for _ in 0..n {
                self.point_ink(x0, y0, ink);
                if e >= 0 {
                    y0 += ys;
                    e -= dx;
                }
                e += dy;
                x0 += xs;
            }
        } else {
            let n = dy;
            dx += dx;
            let mut e = dx - dy;
            dy += dy;
            for _ in 0..n {
                self.point_ink(x0, y0, ink);
                if e >= 0 {
                    x0 += xs;
                    e -= dy;
                }
                e += dx;
                y0 += ys;
            }
        }
    }
}

/// `polygon_generic` (scan-line fill); `hline` is called with (x0, y, x1).
fn polygon_generic(im_h: usize, edges: &[Edge], hline: &mut dyn FnMut(i32, i32, i32)) {
    if edges.is_empty() {
        return;
    }
    let mut ymin = im_h as i32 - 1;
    let mut ymax = 0i32;
    let mut table: Vec<&Edge> = Vec::new();
    for e in edges {
        ymin = ymin.min(e.ymin);
        ymax = ymax.max(e.ymax);
        if e.ymin == e.ymax {
            hline(e.xmin, e.ymin, e.xmax);
            continue;
        }
        table.push(e);
    }
    if ymin < 0 {
        ymin = 0;
    }
    if ymax > im_h as i32 {
        ymax = im_h as i32;
    }
    let mut xx = vec![0f32; table.len() * 2];
    let at = |e: &Edge, y: i32| (y - e.y0) as f32 * e.dx + e.x0 as f32;
    while ymin <= ymax {
        let mut j = 0usize;
        for i in 0..table.len() {
            let cur = table[i];
            if ymin >= cur.ymin && ymin <= cur.ymax {
                xx[j] = at(cur, ymin);
                j += 1;
                if ymin == cur.ymax && ymin < ymax {
                    xx[j] = xx[j - 1];
                    j += 1;
                } else if (ymin == cur.ymin || ymin == cur.ymax) && cur.dx != 0.0 {
                    for other in table.iter().take(i) {
                        if (ymin != other.ymin && ymin != other.ymax) || other.dx == 0.0 {
                            continue;
                        }
                        if xx[j - 1].round() == at(other, ymin).round() {
                            let offset = if ymin == cur.ymax { -1 } else { 1 };
                            let adj = at(cur, ymin + offset);
                            if ymin + offset >= other.ymin && ymin + offset <= other.ymax {
                                let adj_other = at(other, ymin + offset);
                                if xx[j - 1] > adj + 1.0 && xx[j - 1] > adj_other + 1.0 {
                                    xx[j - 1] = adj.max(adj_other).round() + 1.0;
                                } else if xx[j - 1] < adj - 1.0 && xx[j - 1] < adj_other - 1.0 {
                                    xx[j - 1] = adj.min(adj_other).round() - 1.0;
                                }
                                break;
                            }
                        }
                    }
                }
            }
        }
        xx[..j].sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let mut i = 1;
        while i < j {
            hline(round_up_f32(xx[i - 1]), ymin, round_down_f32(xx[i]));
            i += 2;
        }
        ymin += 1;
    }
}

fn wide_line_edges(x0: i32, y0: i32, x1: i32, y1: i32, width: i32) -> Option<[Edge; 4]> {
    let dx = x1 - x0;
    let dy = y1 - y0;
    if dx == 0 && dy == 0 {
        return None;
    }
    let big = (dx as f64).hypot(dy as f64);
    let small = (width - 1) as f64 / 2.0;
    let ratio_max = round_up_f64(small) as f64 / big;
    let ratio_min = round_down_f64(small) as f64 / big;
    let dxmin = round_down_f64(ratio_min * dy as f64);
    let dxmax = round_down_f64(ratio_max * dy as f64);
    let dymin = round_down_f64(ratio_min * dx as f64);
    let dymax = round_down_f64(ratio_max * dx as f64);
    let v = [
        (x0 - dxmin, y0 + dymax),
        (x1 - dxmin, y1 + dymax),
        (x1 + dxmax, y1 - dymin),
        (x0 + dxmax, y0 - dymin),
    ];
    Some([
        add_edge(v[0].0, v[0].1, v[1].0, v[1].1),
        add_edge(v[1].0, v[1].1, v[2].0, v[2].1),
        add_edge(v[2].0, v[2].1, v[3].0, v[3].1),
        add_edge(v[3].0, v[3].1, v[0].0, v[0].1),
    ])
}

fn draw_wide_line(im: &mut Image, x0: i32, y0: i32, x1: i32, y1: i32, ink: [u8; 4], width: i32, mask: Option<&Mask>) {
    match wide_line_edges(x0, y0, x1, y1, width) {
        None => im.point_ink(x0, y0, ink),
        Some(e) => {
            let h = im.height;
            polygon_generic(h, &e, &mut |a, y, b| im.hline(a, y, b, ink, mask));
        }
    }
}

// ---------------------------------------------------------------------------------------------
// ellipses

struct Quarter {
    a: i32,
    b: i32,
    cx: i32,
    cy: i32,
    ex: i32,
    ey: i32,
    a2: i64,
    b2: i64,
    a2b2: i64,
    finished: bool,
}

impl Quarter {
    fn new(a: i32, b: i32) -> Quarter {
        if a < 0 || b < 0 {
            return Quarter {
                a,
                b,
                cx: 0,
                cy: 0,
                ex: 0,
                ey: 0,
                a2: 0,
                b2: 0,
                a2b2: 0,
                finished: true,
            };
        }
        let a2 = a.wrapping_mul(a) as i64;
        let b2 = b.wrapping_mul(b) as i64;
        Quarter {
            a,
            b,
            cx: a,
            cy: b % 2,
            ex: a % 2,
            ey: b,
            a2,
            b2,
            a2b2: a2.wrapping_mul(b2),
            finished: false,
        }
    }

    fn delta(&self, x: i64, y: i64) -> i64 {
        (self.a2 * y * y + self.b2 * x * x - self.a2b2).abs()
    }

    fn next(&mut self) -> Option<(i32, i32)> {
        if self.finished {
            return None;
        }
        let ret = (self.cx, self.cy);
        if self.cx == self.ex && self.cy == self.ey {
            self.finished = true;
        } else {
            let mut nx = self.cx;
            let mut ny = self.cy + 2;
            let mut ndelta = self.delta(nx as i64, ny as i64);
            if nx > 1 {
                let newdelta = self.delta(self.cx as i64 - 2, self.cy as i64 + 2);
                if ndelta > newdelta {
                    nx = self.cx - 2;
                    ny = self.cy + 2;
                    ndelta = newdelta;
                }
                let newdelta = self.delta(self.cx as i64 - 2, self.cy as i64);
                if ndelta > newdelta {
                    nx = self.cx - 2;
                    ny = self.cy;
                }
            }
            self.cx = nx;
            self.cy = ny;
        }
        let _ = (self.a, self.b);
        Some(ret)
    }
}

struct EllipseState {
    st_o: Quarter,
    st_i: Quarter,
    py: i32,
    pl: i32,
    pr: i32,
    cy: [i32; 4],
    cl: [i32; 4],
    cr: [i32; 4],
    bufcnt: i32,
    finished: bool,
    leftmost: i32,
}

impl EllipseState {
    fn new(a: i32, b: i32, w: i32) -> EllipseState {
        let mut s = EllipseState {
            st_o: Quarter::new(a, b),
            st_i: Quarter::new(0, 0),
            py: 0,
            pl: 0,
            pr: 0,
            cy: [0; 4],
            cl: [0; 4],
            cr: [0; 4],
            bufcnt: 0,
            finished: true,
            leftmost: a % 2,
        };
        if w < 1 {
            return s;
        }
        match s.st_o.next() {
            None => {}
            Some((x, y)) => {
                s.pr = x;
                s.py = y;
                s.finished = false;
                s.st_i = Quarter::new(a - 2 * (w - 1), b - 2 * (w - 1));
                s.pl = s.leftmost;
            }
        }
        s
    }

    fn next(&mut self) -> Option<(i32, i32, i32)> {
        if self.bufcnt == 0 {
            if self.finished {
                return None;
            }
            let y = self.py;
            let mut l = self.pl;
            let r = self.pr;
            let mut last = (0, 0);
            let mut ended = true;
            while let Some(p) = self.st_o.next() {
                last = p;
                if p.1 > y {
                    ended = false;
                    break;
                }
            }
            if ended {
                self.finished = true;
            } else {
                self.pr = last.0;
                self.py = last.1;
            }
            let mut last_i = (0, 0);
            let mut i_ended = true;
            while let Some(p) = self.st_i.next() {
                last_i = p;
                if p.1 > y {
                    i_ended = false;
                    break;
                }
                l = p.0;
            }
            self.pl = if i_ended { self.leftmost } else { last_i.0 };
            let mut n = 0usize;
            if (l > 0 || l < r) && y > 0 {
                self.cl[n] = if l == 0 { 2 } else { l };
                self.cy[n] = y;
                self.cr[n] = r;
                n += 1;
            }
            if y > 0 {
                self.cl[n] = -r;
                self.cy[n] = y;
                self.cr[n] = -l;
                n += 1;
            }
            if l > 0 || l < r {
                self.cl[n] = if l == 0 { 2 } else { l };
                self.cy[n] = -y;
                self.cr[n] = r;
                n += 1;
            }
            self.cl[n] = -r;
            self.cy[n] = -y;
            self.cr[n] = -l;
            n += 1;
            self.bufcnt = n as i32;
        }
        self.bufcnt -= 1;
        let k = self.bufcnt as usize;
        Some((self.cl[k], self.cy[k], self.cr[k]))
    }
}

enum Clip {
    Half { a: f64, b: f64, c: f64 },
    And(Box<Clip>, Box<Clip>),
    Or(Box<Clip>, Box<Clip>),
}

fn half(a: f64, b: f64, c: f64) -> Box<Clip> {
    Box::new(Clip::Half { a, b, c })
}

fn clip_transpose(c: &mut Clip) {
    match c {
        Clip::Half { a, b, .. } => std::mem::swap(a, b),
        Clip::And(l, r) | Clip::Or(l, r) => {
            clip_transpose(l);
            clip_transpose(r);
        }
    }
}

type Events = Vec<(i32, i8)>;

fn clip_do(root: &Option<Clip>, x0: i32, y: i32, x1: i32) -> Events {
    let Some(root) = root else {
        return vec![(x0, 1), (x1, -1)];
    };
    clip_node(root, x0, y, x1)
}

fn clip_node(node: &Clip, mut x0: i32, y: i32, mut x1: i32) -> Events {
    match node {
        Clip::Half { a, b, c } => {
            let eps = 1e-9;
            let (a, b, c) = (*a, *b, *c);
            let yf = y as f64;
            if a.abs() < eps {
                if b * yf + c < -eps {
                    x0 = 1;
                    x1 = 0;
                }
            } else {
                let ix = -(b * yf + c) / a;
                if a * x0 as f64 + b * yf + c < eps {
                    x0 = (x0 as f64).max(ix).round() as i32;
                }
                if a * x1 as f64 + b * yf + c < eps {
                    x1 = (x1 as f64).min(ix).round() as i32;
                }
            }
            if x0 <= x1 { vec![(x0, 1), (x1, -1)] } else { Vec::new() }
        }
        Clip::And(l, r) | Clip::Or(l, r) => {
            let is_or = matches!(node, Clip::Or(..));
            let l1 = clip_node(l, x0, y, x1);
            let l2 = clip_node(r, x0, y, x1);
            let mut out: Events = Vec::new();
            let (mut i1, mut i2) = (0usize, 0usize);
            let (mut k1, mut k2) = (0i32, 0i32);
            while i1 < l1.len() || i2 < l2.len() {
                let take1 = i2 >= l2.len()
                    || (i1 < l1.len() && (l1[i1].0 < l2[i2].0 || (l1[i1].0 == l2[i2].0 && l1[i1].1 > l2[i2].1)));
                let t = if take1 {
                    i1 += 1;
                    k1 += l1[i1 - 1].1 as i32;
                    l1[i1 - 1]
                } else {
                    i2 += 1;
                    k2 += l2[i2 - 1].1 as i32;
                    l2[i2 - 1]
                };
                let tail = out.last().map(|e| e.1);
                let keep = if is_or {
                    (t.1 == 1 && (tail.is_none() || tail == Some(-1))) || (t.1 == -1 && k1 == 0 && k2 == 0)
                } else {
                    (t.1 == 1 && (tail.is_none() || tail == Some(-1)) && k1 > 0 && k2 > 0)
                        || (t.1 == -1 && tail == Some(1) && (k1 == 0 || k2 == 0))
                };
                if keep {
                    out.push(t);
                }
            }
            out
        }
    }
}

fn fmod(a: f64, b: f64) -> f64 {
    a % b
}

/// `normalize_angles`.
fn normalize_angles(al: &mut f32, ar: &mut f32) {
    if *ar - *al >= 360.0 {
        *al = 0.0;
        *ar = 360.0;
    } else {
        let a0 = *al as f64;
        *al = fmod(if *al < 0.0 { 360.0 - fmod(-a0, 360.0) } else { a0 }, 360.0) as f32;
        let d = if *ar < *al {
            360.0 - fmod((*al - *ar) as f64, 360.0)
        } else {
            (*ar - *al) as f64
        };
        *ar = (*al as f64 + fmod(d, 360.0)) as f32;
    }
}

fn arc_tree(a: i32, b: i32, mut al: f32, mut ar: f32) -> Option<Clip> {
    if a < b {
        let mut t = arc_tree(b, a, 90.0 - ar, 90.0 - al);
        if let Some(t) = t.as_mut() {
            clip_transpose(t);
        }
        return t;
    }
    normalize_angles(&mut al, &mut ar);
    if ar == al + 360.0 {
        return None;
    }
    let (af, bf) = (a as f64, b as f64);
    let (rl, rr) = (al as f64 * PI, ar as f64 * PI);
    let lc = Clip::Half {
        a: -af * (rl / 180.0).sin(),
        b: bf * (rl / 180.0).cos(),
        c: (a.wrapping_mul(a).wrapping_sub(b.wrapping_mul(b))) as f64 * (rl / 90.0).sin() / 2.0,
    };
    let rc = Clip::Half {
        a: af * (rr / 180.0).sin(),
        b: -bf * (rr / 180.0).cos(),
        c: (b.wrapping_mul(b).wrapping_sub(a.wrapping_mul(a))) as f64 * (rr / 90.0).sin() / 2.0,
    };
    let and_or = ar - al < 180.0;
    let pair = |l: Clip, r: Clip, and: bool| {
        if and {
            Clip::And(Box::new(l), Box::new(r))
        } else {
            Clip::Or(Box::new(l), Box::new(r))
        }
    };
    if fmod(al as f64, 180.0) == 0.0 || fmod(ar as f64, 180.0) == 0.0 {
        Some(pair(lc, rc, and_or))
    } else if (((al / 180.0) as i32) + ((ar / 180.0) as i32)) % 2 == 1 {
        let bl = if ((al / 180.0) as i32) % 2 == 0 { 1.0 } else { -1.0 };
        let br = if ((ar / 180.0) as i32) % 2 == 0 { 1.0 } else { -1.0 };
        Some(Clip::Or(
            Box::new(Clip::And(half(0.0, bl, 0.0), Box::new(lc))),
            Box::new(Clip::And(half(0.0, br, 0.0), Box::new(rc))),
        ))
    } else {
        let bsign = if ar < 180.0 || ar > 540.0 { 1.0 } else { -1.0 };
        Some(pair(
            pair(lc, rc, and_or),
            Clip::Half {
                a: 0.0,
                b: bsign,
                c: 0.0,
            },
            and_or,
        ))
    }
}

fn pie_tree(a: i32, b: i32, al: f32, ar: f32) -> Clip {
    let (af, bf) = (a as f64, b as f64);
    let xl = af * (al as f64 * PI / 180.0).cos();
    let xr = af * (ar as f64 * PI / 180.0).cos();
    let yl = bf * (al as f64 * PI / 180.0).sin();
    let yr = bf * (ar as f64 * PI / 180.0).sin();
    let lc = Clip::Half { a: -yl, b: xl, c: 0.0 };
    let rc = Clip::Half { a: yr, b: -xr, c: 0.0 };
    let root = if ar - al < 180.0 {
        Clip::And(Box::new(lc), Box::new(rc))
    } else {
        Clip::Or(Box::new(lc), Box::new(rc))
    };
    if ar - al < 90.0 {
        Clip::And(Box::new(root), half((xl + xr) / 2.0, (yl + yr) / 2.0, 0.0))
    } else {
        root
    }
}

impl Image {
    fn ellipse_new(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, ink: [u8; 4], fill: bool, mut width: i32) {
        let a = x1 - x0;
        let b = y1 - y0;
        if a < 0 || b < 0 {
            return;
        }
        if fill {
            width = a + b;
        }
        let mut st = EllipseState::new(a, b, width);
        while let Some((xa, y, xb)) = st.next() {
            self.hline(x0 + (xa + a) / 2, y0 + (y + b) / 2, x0 + (xb + a) / 2, ink, None);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn clip_ellipse(
        &mut self,
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        ink: [u8; 4],
        width: i32,
        tree: impl FnOnce(i32, i32) -> Option<Clip>,
    ) {
        let a = x1 - x0;
        let b = y1 - y0;
        if a < 0 || b < 0 {
            return;
        }
        let root = tree(a, b);
        let mut st = EllipseState::new(a, b, width);
        let mut head: VecDeque<i32> = VecDeque::new();
        let mut cur_y = 0;
        loop {
            while head.is_empty() {
                match st.next() {
                    Some((xa, y, xb)) => {
                        head = clip_do(&root, xa, y, xb).into_iter().map(|e| e.0).collect();
                        cur_y = y;
                    }
                    None => break,
                }
            }
            let (Some(xa), Some(xb)) = (head.pop_front(), head.pop_front()) else {
                break;
            };
            self.hline(x0 + (xa + a) / 2, y0 + (cur_y + b) / 2, x0 + (xb + a) / 2, ink, None);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Python level API

fn flat_box(xy: &[f64]) -> Result<[f64; 4]> {
    if xy.len() != 4 {
        return Err(Error::Value(
            "Coordinate list must contain exactly 2 coordinates".into(),
        ));
    }
    if xy[2] < xy[0] {
        return value_err("x1 must be greater than or equal to x0");
    }
    if xy[3] < xy[1] {
        return value_err("y1 must be greater than or equal to y0");
    }
    Ok([xy[0], xy[1], xy[2], xy[3]])
}

fn ibox(b: [f64; 4]) -> [i32; 4] {
    [b[0] as i32, b[1] as i32, b[2] as i32, b[3] as i32]
}

impl<'a> Draw<'a> {
    pub fn new(im: &'a mut Image) -> Draw<'a> {
        Draw { im }
    }

    /// `ImageDraw._getink(ink, fill)`: returns `(outline_ink, fill_ink)`.
    #[allow(clippy::type_complexity)]
    fn inks(&self, outline: Option<Color>, fill: Option<Color>) -> Result<(Option<[u8; 4]>, Option<[u8; 4]>)> {
        if outline.is_none() && fill.is_none() {
            // default ink is `draw_ink(-1)`: white for colour modes, CLIP8(-1) = 0 for L
            let ink = if self.im.mode == Mode::L {
                [0, 0, 0, 0]
            } else {
                [255, 255, 255, 255]
            };
            return Ok((Some(ink), None));
        }
        let m = self.im.mode;
        Ok((
            outline.map(|c| getink(m, c)).transpose()?,
            fill.map(|c| getink(m, c)).transpose()?,
        ))
    }

    /// `ImageDraw.line(xy, fill, width)` (no `joint`). `xy` is the flattened point list.
    pub fn line(&mut self, xy: &[f64], fill: Color, width: i32) -> Result<()> {
        let ink = getink(self.im.mode, fill)?;
        let n = xy.len() / 2;
        if width <= 1 {
            let mut last = None;
            for i in 0..n.saturating_sub(1) {
                let p = &xy[i * 2..i * 2 + 4];
                self.im
                    .line_ink(p[0] as i32, p[1] as i32, p[2] as i32, p[3] as i32, ink);
                last = Some(p);
            }
            if let Some(p) = last {
                self.im.point_ink(p[2] as i32, p[3] as i32, ink);
            }
        } else {
            for i in 0..n.saturating_sub(1) {
                let p = &xy[i * 2..i * 2 + 4];
                draw_wide_line(
                    self.im,
                    p[0] as i32,
                    p[1] as i32,
                    p[2] as i32,
                    p[3] as i32,
                    ink,
                    width,
                    None,
                );
            }
        }
        Ok(())
    }

    /// `ImageDraw.line(xy, fill, width, joint="curve")`: the line, then a filled pie slice (and, for
    /// `width > 8`, a 3 px bridge) at every inner vertex, exactly as `ImageDraw.py` does.
    pub fn line_curve(&mut self, xy: &[f64], fill: Color, width: i32) -> Result<()> {
        self.line(xy, fill, width)?;
        if width <= 4 {
            return Ok(());
        }
        let points: Vec<(f64, f64)> = xy.chunks_exact(2).map(|p| (p[0], p[1])).collect();
        let w2 = f64::from(width) / 2.0;
        let angle = |start: (f64, f64), end: (f64, f64)| {
            (end.0 - start.0).atan2(start.1 - end.1).to_degrees().rem_euclid(360.0)
        };
        let coord_at_angle = |c: (f64, f64), angle: f64| {
            let angle = angle - 90.0;
            let distance = w2 - 1.0;
            let step = |p: f64, d: f64| p + if d > 0.0 { d.floor() } else { d.ceil() };
            (
                step(c.0, distance * angle.to_radians().cos()),
                step(c.1, distance * angle.to_radians().sin()),
            )
        };
        for i in 1..points.len().saturating_sub(1) {
            let point = points[i];
            let (a0, a1) = (angle(points[i - 1], point), angle(point, points[i + 1]));
            if a0 == a1 {
                continue; // a straight line needs no joint
            }
            let flipped = (a1 > a0 && a1 - 180.0 > a0) || (a1 < a0 && a1 + 180.0 > a0);
            let coords = [
                point.0 - w2 + 1.0,
                point.1 - w2 + 1.0,
                point.0 + w2 - 1.0,
                point.1 + w2 - 1.0,
            ];
            let (start, end) = if flipped {
                (a1 + 90.0, a0 + 90.0)
            } else {
                (a0 - 90.0, a1 - 90.0)
            };
            self.pieslice(&coords, start - 90.0, end - 90.0, fill)?;
            if width > 8 {
                let (b0, b1) = if flipped {
                    (a0 + 90.0, a1 + 90.0)
                } else {
                    (a0 - 90.0, a1 - 90.0)
                };
                let (g0, g1) = (coord_at_angle(point, b0), coord_at_angle(point, b1));
                self.line(&[g0.0, g0.1, point.0, point.1, g1.0, g1.1], fill, 3)?;
            }
        }
        Ok(())
    }

    /// `draw_rectangle(xy, ink, 1)` as Python calls it: the C wrapper rejects unordered boxes.
    fn fill_rect_checked(&mut self, b: [f64; 4], ink: [u8; 4]) -> Result<()> {
        flat_box(&b)?;
        self.rect_ink(b, ink, true, 0);
        Ok(())
    }

    fn rect_ink(&mut self, b: [f64; 4], ink: [u8; 4], fill: bool, width: i32) {
        let [x0, mut y0, x1, mut y1] = ibox(b);
        if y0 > y1 {
            std::mem::swap(&mut y0, &mut y1);
        }
        if fill {
            if y0 < 0 {
                y0 = 0;
            } else if y0 >= self.im.height as i32 {
                return;
            }
            if y1 < 0 {
                return;
            } else if y1 > self.im.height as i32 {
                y1 = self.im.height as i32;
            }
            for y in y0..=y1 {
                self.im.hline(x0, y, x1, ink, None);
            }
        } else {
            let width = if width == 0 { 1 } else { width };
            for i in 0..width {
                self.im.hline(x0, y0 + i, x1, ink, None);
                self.im.hline(x0, y1 - i, x1, ink, None);
                self.im.line_ink(x1 - i, y0 + width, x1 - i, y1 - width + 1, ink);
                self.im.line_ink(x0 + i, y0 + width, x0 + i, y1 - width + 1, ink);
            }
        }
    }

    /// `ImageDraw.rectangle(xy, fill, outline, width)`; `xy` = `[x0, y0, x1, y1]`.
    pub fn rectangle(&mut self, xy: &[f64], fill: Option<Color>, outline: Option<Color>, width: i32) -> Result<()> {
        let b = flat_box(xy)?;
        let (ink, fill_ink) = self.inks(outline, fill)?;
        if let Some(f) = fill_ink {
            self.rect_ink(b, f, true, 0);
        }
        if let Some(i) = ink
            && Some(i) != fill_ink
            && width != 0
        {
            self.rect_ink(b, i, false, width);
        }
        Ok(())
    }

    /// `ImageDraw.ellipse(xy, fill, outline, width)`.
    pub fn ellipse(&mut self, xy: &[f64], fill: Option<Color>, outline: Option<Color>, width: i32) -> Result<()> {
        let b = ibox(flat_box(xy)?);
        let (ink, fill_ink) = self.inks(outline, fill)?;
        if let Some(f) = fill_ink {
            self.im.ellipse_new(b[0], b[1], b[2], b[3], f, true, 0);
        }
        if let Some(i) = ink
            && Some(i) != fill_ink
            && width != 0
        {
            self.im.ellipse_new(b[0], b[1], b[2], b[3], i, false, width);
        }
        Ok(())
    }

    fn draw_arc(&mut self, b: [i32; 4], start: f64, end: f64, ink: [u8; 4], width: i32) {
        let (mut s, mut e) = (start as f32, end as f32);
        normalize_angles(&mut s, &mut e);
        if s + 360.0 == e {
            self.im.ellipse_new(b[0], b[1], b[2], b[3], ink, false, width);
            return;
        }
        if s == e {
            return;
        }
        self.im
            .clip_ellipse(b[0], b[1], b[2], b[3], ink, width, |a, bb| arc_tree(a, bb, s, e));
    }

    /// `ImageDraw.arc(xy, start, end, fill, width)`.
    pub fn arc(&mut self, xy: &[f64], start: f64, end: f64, fill: Color, width: i32) -> Result<()> {
        let b = ibox(flat_box(xy)?);
        let ink = getink(self.im.mode, fill)?;
        self.draw_arc(b, start, end, ink, width);
        Ok(())
    }

    fn draw_pieslice_filled(&mut self, b: [i32; 4], start: f64, end: f64, ink: [u8; 4]) {
        let (mut s, mut e) = (start as f32, end as f32);
        normalize_angles(&mut s, &mut e);
        if s + 360.0 == e {
            self.im.ellipse_new(b[0], b[1], b[2], b[3], ink, true, 0);
            return;
        }
        if s == e {
            return;
        }
        let w = b[2] + b[3] - b[0] - b[1];
        self.im
            .clip_ellipse(b[0], b[1], b[2], b[3], ink, w, |a, bb| Some(pie_tree(a, bb, s, e)));
    }

    /// `ImageDraw.pieslice(xy, start, end, fill)` (filled only; outlines are not ported).
    pub fn pieslice(&mut self, xy: &[f64], start: f64, end: f64, fill: Color) -> Result<()> {
        let b = ibox(flat_box(xy)?);
        let ink = getink(self.im.mode, fill)?;
        self.draw_pieslice_filled(b, start, end, ink);
        Ok(())
    }

    fn polygon_edges(xy: &[i32]) -> Vec<Edge> {
        let count = xy.len() / 2;
        let mut e: Vec<Edge> = Vec::with_capacity(count);
        let mut i = 0;
        while i + 1 < count {
            let (x0, y0, x1, y1) = (xy[i * 2], xy[i * 2 + 1], xy[i * 2 + 2], xy[i * 2 + 3]);
            if y0 == y1 && i != 0 && y0 == xy[i * 2 - 1] {
                let last = e.len() - 1;
                if x1 > x0 && x0 > xy[i * 2 - 2] {
                    e[last].xmax = x1;
                    i += 1;
                    continue;
                } else if x1 < x0 && x0 < xy[i * 2 - 2] {
                    e[last].xmin = x1;
                    i += 1;
                    continue;
                }
            }
            e.push(add_edge(x0, y0, x1, y1));
            i += 1;
        }
        if xy[i * 2] != xy[0] || xy[i * 2 + 1] != xy[1] {
            e.push(add_edge(xy[i * 2], xy[i * 2 + 1], xy[0], xy[1]));
        }
        e
    }

    fn polygon_fill(&mut self, xy: &[i32], ink: [u8; 4]) {
        let e = Self::polygon_edges(xy);
        let h = self.im.height;
        polygon_generic(h, &e, &mut |a, y, b| self.im.hline(a, y, b, ink, None));
    }

    fn polygon_outline(&mut self, xy: &[i32], ink: [u8; 4], width: i32, mask: Option<&Mask>) {
        let count = xy.len() / 2;
        if width == 1 {
            for i in 0..count - 1 {
                self.im
                    .line_ink(xy[i * 2], xy[i * 2 + 1], xy[i * 2 + 2], xy[i * 2 + 3], ink);
            }
            self.im
                .line_ink(xy[(count - 1) * 2], xy[(count - 1) * 2 + 1], xy[0], xy[1], ink);
        } else {
            for i in 0..count - 1 {
                draw_wide_line(
                    self.im,
                    xy[i * 2],
                    xy[i * 2 + 1],
                    xy[i * 2 + 2],
                    xy[i * 2 + 3],
                    ink,
                    width,
                    mask,
                );
            }
            draw_wide_line(
                self.im,
                xy[(count - 1) * 2],
                xy[(count - 1) * 2 + 1],
                xy[0],
                xy[1],
                ink,
                width,
                mask,
            );
        }
    }

    /// `ImageDraw.polygon(xy, fill, outline, width)`; `xy` is the flattened vertex list.
    pub fn polygon(&mut self, xy: &[f64], fill: Option<Color>, outline: Option<Color>, width: i32) -> Result<()> {
        if xy.len() < 4 || !xy.len().is_multiple_of(2) {
            return value_err("coordinate list must contain at least 2 coordinates");
        }
        let ixy: Vec<i32> = xy.iter().map(|v| *v as i32).collect();
        let (ink, fill_ink) = self.inks(outline, fill)?;
        if let Some(f) = fill_ink {
            self.polygon_fill(&ixy, f);
        }
        if let Some(i) = ink
            && Some(i) != fill_ink
            && width != 0
        {
            if width == 1 {
                self.polygon_outline(&ixy, i, 1, None);
            } else {
                // To avoid expanding the polygon outwards, use the fill as a mask
                let (w, h) = (self.im.width, self.im.height);
                let mut mask = Mask {
                    w,
                    data: vec![false; w * h],
                };
                let edges = Self::polygon_edges(&ixy);
                polygon_generic(h, &edges, &mut |a, y, b| {
                    if y < 0 || y >= h as i32 {
                        return;
                    }
                    for x in a.max(0)..=b.min(w as i32 - 1) {
                        mask.data[y as usize * w + x as usize] = true;
                    }
                });
                self.polygon_outline(&ixy, i, width * 2 - 1, Some(&mask));
            }
        }
        Ok(())
    }

    /// `ImageDraw.rounded_rectangle(xy, radius, fill, outline, width, corners=all)`.
    pub fn rounded_rectangle(
        &mut self,
        xy: &[f64],
        radius: f64,
        fill: Option<Color>,
        outline: Option<Color>,
        width: i32,
    ) -> Result<()> {
        let b = flat_box(xy)?;
        let (x0, y0, x1, y1) = (
            b[0].round_ties_even(),
            b[1].round_ties_even(),
            b[2].round_ties_even(),
            b[3].round_ties_even(),
        );
        let mut d = radius * 2.0;
        let full_x = d >= x1 - x0 - 1.0;
        if full_x {
            d = x1 - x0;
        }
        let full_y = d >= y1 - y0 - 1.0;
        if full_y {
            d = y1 - y0;
        }
        if full_x && full_y {
            return self.ellipse(xy, fill, outline, width);
        }
        if d == 0.0 {
            return self.rectangle(xy, fill, outline, width);
        }
        let r = (d / 2.0).floor();
        let (ink, fill_ink) = self.inks(outline, fill)?;
        // `x0 + d` etc. stay floats exactly as in the Python code and are truncated when drawn
        let mut corner_parts: Vec<([f64; 4], f64, f64)> = Vec::new();
        if full_x {
            corner_parts.push(([x0, y0, x0 + d, y0 + d], 180.0, 360.0));
            corner_parts.push(([x0, y1 - d, x0 + d, y1], 0.0, 180.0));
        } else if full_y {
            corner_parts.push(([x0, y0, x0 + d, y0 + d], 90.0, 270.0));
            corner_parts.push(([x1 - d, y0, x1, y0 + d], 270.0, 90.0));
        } else {
            corner_parts.push(([x0, y0, x0 + d, y0 + d], 180.0, 270.0));
            corner_parts.push(([x1 - d, y0, x1, y0 + d], 270.0, 360.0));
            corner_parts.push(([x1 - d, y1 - d, x1, y1], 0.0, 90.0));
            corner_parts.push(([x0, y1 - d, x0 + d, y1], 90.0, 180.0));
        }
        let wf = width as f64;
        if let Some(f) = fill_ink {
            for (bx, s, e) in &corner_parts {
                self.draw_pieslice_filled(ibox(*bx), *s, *e, f);
            }
            if full_x {
                self.fill_rect_checked([x0, y0 + r + 1.0, x1, y1 - r - 1.0], f)?;
            } else if x1 - r - 1.0 > x0 + r + 1.0 {
                self.fill_rect_checked([x0 + r + 1.0, y0, x1 - r - 1.0, y1], f)?;
            }
            if !full_x && !full_y {
                let left = [x0, y0 + r + 1.0, x0 + r, y1 - r - 1.0];
                self.fill_rect_checked(left, f)?;
                let right = [x1 - r, y0 + r + 1.0, x1, y1 - r - 1.0];
                self.fill_rect_checked(right, f)?;
            }
        }
        if let Some(i) = ink
            && Some(i) != fill_ink
            && width != 0
        {
            for (bx, s, e) in &corner_parts {
                self.draw_arc(ibox(*bx), *s, *e, i, width);
            }
            if !full_x {
                self.fill_rect_checked([x0 + r + 1.0, y0, x1 - r - 1.0, y0 + wf - 1.0], i)?;
                self.fill_rect_checked([x0 + r + 1.0, y1 - wf + 1.0, x1 - r - 1.0, y1], i)?;
            }
            if !full_y {
                self.fill_rect_checked([x0, y0 + r + 1.0, x0 + wf - 1.0, y1 - r - 1.0], i)?;
                self.fill_rect_checked([x1 - wf + 1.0, y0 + r + 1.0, x1, y1 - r - 1.0], i)?;
            }
        }
        Ok(())
    }
}

/// `ImageColor.getcolor("#rgb" | "#rrggbb", mode)` as an ink list for [`Draw`] / [`crate::Image::new`].
pub fn hex_color(s: &str, mode: Mode) -> Result<Vec<i32>> {
    let h = s
        .strip_prefix('#')
        .ok_or_else(|| Error::Value(format!("unknown color specifier: {s:?}")))?;
    let digit = |c: char| c.to_digit(16).map(|v| v as i32);
    let ds: Vec<i32> = h
        .chars()
        .map(digit)
        .collect::<Option<_>>()
        .ok_or_else(|| Error::Value(format!("unknown color specifier: {s:?}")))?;
    let rgb = match ds.len() {
        3 => [ds[0] * 17, ds[1] * 17, ds[2] * 17],
        6 => [ds[0] * 16 + ds[1], ds[2] * 16 + ds[3], ds[4] * 16 + ds[5]],
        _ => return Err(Error::Value(format!("unknown color specifier: {s:?}"))),
    };
    Ok(match mode {
        Mode::L => vec![(rgb[0] * 19595 + rgb[1] * 38470 + rgb[2] * 7471 + 0x8000) >> 16],
        Mode::Rgba => vec![rgb[0], rgb[1], rgb[2], 255],
        _ => rgb.to_vec(),
    })
}
