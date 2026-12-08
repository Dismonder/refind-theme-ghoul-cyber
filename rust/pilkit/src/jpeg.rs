//! Pure-Rust port of the libjpeg-turbo 3.1.3 decompressor path that Pillow 12.1.1 drives
//! (`src/libImaging/JpegDecode.c`): `JDCT_ISLOW` inverse DCT (`jidctint.c`), fancy "triangle" chroma
//! upsampling (`jdsample.c` + the context rows of `jdmainct.c`) and the table driven YCbCr to RGB
//! conversion (`jdcolor.c`), fed by Huffman entropy decoding of baseline and progressive scans
//! (`jdhuff.c`, `jdphuff.c`, `jdmarker.c`). Pillow keeps libjpeg's defaults (`dct_method` = ISLOW,
//! `do_fancy_upsampling` = TRUE, `do_block_smoothing` = TRUE, no scaling) unless `Image.draft()` is
//! used, which the theme builder never does, so the merged upsampler (`jdmerge.c`) is not reached.
//!
//! Supported: 8-bit sequential and progressive Huffman files with 1 or 3 components. Everything else
//! (arithmetic coding, 12 bit, lossless, CMYK/YCCK, 2 or 4 components, truncated data, broken restart
//! markers, progressive files that would need libjpeg's block smoothing) is an error, not a guess.
//! Valid files give exactly the bytes libjpeg-turbo gives.

use crate::image::{Error, Result, buffer_len, check_pixel_limit};

/// `jpeg_natural_order` (jutils.c) including the 16 extra entries that keep corrupt run lengths in range.
const NATURAL: [u8; 80] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21,
    28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54,
    47, 55, 62, 63, 63, 63, 63, 63, 63, 63, 63, 63, 63, 63, 63, 63, 63, 63, 63, 63,
];

fn fail<T>(msg: &str) -> Result<T> {
    Err(Error::Decode(msg.to_string()))
}

/// A decoded JPEG: interleaved 8-bit samples, 1 channel (gray) or 3 channels (RGB).
pub struct Jpeg {
    pub width: usize,
    pub height: usize,
    pub channels: usize,
    pub data: Vec<u8>,
    /// Payload of the first `Exif\0\0` APP1 segment (the same one Pillow reads), when present.
    pub exif: Option<Vec<u8>>,
}

// ------------------------------------------------------------------------------------------ Huffman

/// A DHT table as stored (`JHUFF_TBL`).
#[derive(Clone)]
struct HuffSpec {
    bits: [u8; 17],
    vals: Vec<u8>,
}

/// `d_derived_tbl` plus an 8-bit lookahead (`HUFF_LOOKAHEAD`): `lookup[i]` = `(length << 8) | symbol`, 0 = longer.
struct Huff {
    lookup: [u16; 256],
    maxcode: [i32; 18],
    valoffset: [i32; 18],
    vals: Vec<u8>,
}

/// `jpeg_make_d_derived_tbl`.
fn make_derived(spec: &HuffSpec, is_dc: bool) -> Result<Huff> {
    let mut huffsize = Vec::with_capacity(257);
    for l in 1..=16usize {
        for _ in 0..spec.bits[l] {
            huffsize.push(l as u32);
        }
    }
    if huffsize.len() > 256 || huffsize.len() > spec.vals.len() {
        return fail("bad Huffman table");
    }
    let mut huffcode = vec![0u32; huffsize.len()];
    let mut code = 0u32;
    let mut p = 0;
    let mut si = huffsize.first().copied().unwrap_or(1);
    while p < huffsize.len() {
        while p < huffsize.len() && huffsize[p] == si {
            huffcode[p] = code;
            code += 1;
            p += 1;
        }
        if code >= (1 << si) {
            return fail("bad Huffman table");
        }
        code <<= 1;
        si += 1;
    }
    let mut t = Huff {
        lookup: [0; 256],
        maxcode: [-1; 18],
        valoffset: [0; 18],
        vals: spec.vals.clone(),
    };
    let mut p = 0usize;
    for l in 1..=16usize {
        if spec.bits[l] != 0 {
            t.valoffset[l] = p as i32 - huffcode[p] as i32;
            p += spec.bits[l] as usize;
            t.maxcode[l] = huffcode[p - 1] as i32;
        }
    }
    t.maxcode[17] = 0xFFFFF;
    let mut p = 0usize;
    for l in 1..=8usize {
        for _ in 0..spec.bits[l] {
            let first = (huffcode[p] << (8 - l)) as usize;
            for k in 0..(1usize << (8 - l)) {
                t.lookup[first + k] = ((l as u16) << 8) | spec.vals[p] as u16;
            }
            p += 1;
        }
    }
    if is_dc && spec.vals[..huffsize.len()].iter().any(|&s| s > 15) {
        return fail("bad Huffman table");
    }
    Ok(t)
}

// ------------------------------------------------------------------------------------------ bit reader

/// `jpeg_fill_bit_buffer` and friends: entropy-coded bytes with FF00 un-stuffing; a marker ends the
/// segment and the rest of the stream reads as zero bits (flagging `insufficient`).
struct Reader<'a> {
    d: &'a [u8],
    pos: usize,
    buf: u64,
    bits: u32,
    /// `unread_marker`: a marker found inside or after the entropy data, not yet handled.
    marker: Option<u8>,
    eof: bool,
    insufficient: bool,
}

impl Reader<'_> {
    fn fill(&mut self) {
        while self.bits <= 56 && self.marker.is_none() {
            let Some(&first) = self.d.get(self.pos) else {
                self.eof = true;
                self.marker = Some(0xD9);
                return;
            };
            self.pos += 1;
            let mut c = first;
            if c == 0xFF {
                loop {
                    let Some(&n) = self.d.get(self.pos) else {
                        self.eof = true;
                        self.marker = Some(0xD9);
                        return;
                    };
                    self.pos += 1;
                    c = n;
                    if c != 0xFF {
                        break;
                    }
                }
                if c == 0 {
                    c = 0xFF;
                } else {
                    self.marker = Some(c);
                    return;
                }
            }
            self.buf = (self.buf << 8) | c as u64;
            self.bits += 8;
        }
    }

    fn peek(&mut self, n: u32) -> u32 {
        if self.bits < n {
            self.fill();
        }
        let mask = (1u64 << n) - 1;
        if self.bits >= n {
            ((self.buf >> (self.bits - n)) & mask) as u32
        } else {
            ((self.buf << (n - self.bits)) & mask) as u32
        }
    }

    fn consume(&mut self, n: u32) {
        if n <= self.bits {
            self.bits -= n;
        } else {
            self.insufficient = true;
            self.bits = 0;
        }
    }

    fn get(&mut self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        let v = self.peek(n);
        self.consume(n);
        v
    }

    /// `HUFF_DECODE` / `jpeg_huff_decode`.
    fn huff(&mut self, t: &Huff) -> Result<u8> {
        let e = t.lookup[self.peek(8) as usize];
        if e != 0 {
            self.consume((e >> 8) as u32);
            return Ok(e as u8);
        }
        let v = self.peek(16);
        for l in 9..=16usize {
            let code = (v >> (16 - l)) as i32;
            if code <= t.maxcode[l] {
                self.consume(l as u32);
                return match t.vals.get((code + t.valoffset[l]) as usize) {
                    Some(&s) => Ok(s),
                    None => fail("bad Huffman code"),
                };
            }
        }
        fail("bad Huffman code")
    }

    /// `next_marker`: skip to the next marker (anything that is not a stuffed FF00 or fill).
    fn next_marker(&mut self) -> Option<u8> {
        loop {
            while *self.d.get(self.pos)? != 0xFF {
                self.pos += 1;
            }
            while *self.d.get(self.pos)? == 0xFF {
                self.pos += 1;
            }
            let c = *self.d.get(self.pos)?;
            self.pos += 1;
            if c != 0 {
                return Some(c);
            }
        }
    }
}

/// `HUFF_EXTEND`.
fn extend(x: i32, s: u32) -> i32 {
    if x < (1 << (s - 1)) { x + ((-1i32 << s) + 1) } else { x }
}

// ------------------------------------------------------------------------------------------ frame

struct Component {
    id: u8,
    h: usize,
    v: usize,
    tq: usize,
    /// Blocks that hold image data (`width_in_blocks`, `height_in_blocks`).
    wib: usize,
    hib: usize,
    /// Allocated blocks per row (whole MCUs).
    bw: usize,
    ds_w: usize,
    ds_h: usize,
    coefs: Vec<i16>,
    quant: Option<[u16; 64]>,
    /// `coef_bits`: Al of the last scan that coded each of the first ten coefficients, -1 = never.
    coef_bits: [i32; 10],
}

struct Frame {
    width: usize,
    height: usize,
    progressive: bool,
    comps: Vec<Component>,
    max_h: usize,
    max_v: usize,
    mcus_x: usize,
    mcus_y: usize,
}

struct ScanComp {
    ci: usize,
    dc: usize,
    ac: usize,
}

struct Scan {
    comps: Vec<ScanComp>,
    ss: usize,
    se: usize,
    ah: u32,
    al: u32,
}

struct Tables {
    dc: [Option<HuffSpec>; 4],
    ac: [Option<HuffSpec>; 4],
    quant: [Option<[u16; 64]>; 4],
    restart_interval: usize,
}

fn derive(spec: &Option<HuffSpec>, is_dc: bool) -> Result<Huff> {
    match spec {
        Some(s) => make_derived(s, is_dc),
        None => fail("missing Huffman table"),
    }
}

/// Decodes one scan into the coefficient arrays (`decode_mcu` of jdhuff.c / jdphuff.c).
fn decode_scan(r: &mut Reader, frame: &mut Frame, tables: &Tables, scan: &Scan) -> Result<()> {
    let n = scan.comps.len();
    let prog = frame.progressive;
    let (dc_first, ac_first, dc_refine, ac_refine);
    if prog {
        let dc_band = scan.ss == 0;
        let mut bad = false;
        if dc_band {
            bad |= scan.se != 0;
        } else {
            bad |= scan.ss > scan.se || scan.se >= 64 || n != 1;
        }
        if scan.ah != 0 {
            bad |= scan.al + 1 != scan.ah;
        }
        bad |= scan.al > 13;
        if bad {
            return fail("bad progression parameters");
        }
        dc_first = dc_band && scan.ah == 0;
        dc_refine = dc_band && scan.ah != 0;
        ac_first = !dc_band && scan.ah == 0;
        ac_refine = !dc_band && scan.ah != 0;
        for sc in &scan.comps {
            let cb = &mut frame.comps[sc.ci].coef_bits;
            for k in scan.ss..=scan.se.min(9) {
                cb[k] = scan.al as i32;
            }
        }
    } else {
        (dc_first, ac_first, dc_refine, ac_refine) = (false, false, false, false);
    }
    let mut dc_tbl: Vec<Option<Huff>> = Vec::new();
    let mut ac_tbl: Vec<Option<Huff>> = Vec::new();
    for sc in &scan.comps {
        dc_tbl.push(if !prog || dc_first {
            Some(derive(&tables.dc[sc.dc & 3], true)?)
        } else {
            None
        });
        ac_tbl.push(if !prog || ac_first || ac_refine {
            Some(derive(&tables.ac[sc.ac & 3], false)?)
        } else {
            None
        });
    }
    if n > 1 {
        let blocks: usize = scan
            .comps
            .iter()
            .map(|s| frame.comps[s.ci].h * frame.comps[s.ci].v)
            .sum();
        if blocks > 10 {
            return fail("MCU too large");
        }
    }
    let (mcus_x, mcus_y) = if n == 1 {
        let c = &frame.comps[scan.comps[0].ci];
        (c.wib, c.hib)
    } else {
        (frame.mcus_x, frame.mcus_y)
    };
    let ri = tables.restart_interval;
    let mut to_go = ri;
    let mut next_rst = 0u8;
    let mut last_dc = [0i32; 4];
    let mut eobrun = 0u32;
    let (p1, m1) = (1i32 << scan.al, -1i32 << scan.al);
    for my in 0..mcus_y {
        for mx in 0..mcus_x {
            if ri > 0 && to_go == 0 {
                // process_restart
                r.bits = 0;
                r.buf = 0;
                if r.marker.is_none() {
                    r.marker = r.next_marker();
                }
                if r.marker != Some(0xD0 + next_rst) {
                    return fail("restart marker out of sequence");
                }
                r.marker = None;
                next_rst = (next_rst + 1) & 7;
                last_dc = [0; 4];
                eobrun = 0;
                to_go = ri;
                r.insufficient = false;
            }
            // `insufficient_data`: leave the MCU zero (DC refinement reads zero bits instead).
            if !r.insufficient || dc_refine {
                for (k, sc) in scan.comps.iter().enumerate() {
                    let comp = &mut frame.comps[sc.ci];
                    let (ch, cv) = if n == 1 { (1, 1) } else { (comp.h, comp.v) };
                    for y in 0..cv {
                        for x in 0..ch {
                            let at = ((my * cv + y) * comp.bw + mx * ch + x) * 64;
                            let block = &mut comp.coefs[at..at + 64];
                            if !prog {
                                let dc = dc_tbl[k].as_ref().unwrap();
                                let s = r.huff(dc)? as u32;
                                let diff = if s != 0 { extend(r.get(s) as i32, s) } else { 0 };
                                last_dc[k] = last_dc[k].wrapping_add(diff);
                                block[0] = last_dc[k] as i16;
                                let ac = ac_tbl[k].as_ref().unwrap();
                                let mut i = 1;
                                while i < 64 {
                                    let sym = r.huff(ac)?;
                                    let (run, s) = ((sym >> 4) as usize, (sym & 15) as u32);
                                    if s != 0 {
                                        i += run;
                                        let v = extend(r.get(s) as i32, s);
                                        block[NATURAL[i] as usize] = v as i16;
                                    } else if run != 15 {
                                        break;
                                    } else {
                                        i += 15;
                                    }
                                    i += 1;
                                }
                            } else if dc_first {
                                let s = r.huff(dc_tbl[k].as_ref().unwrap())? as u32;
                                let diff = if s != 0 { extend(r.get(s) as i32, s) } else { 0 };
                                last_dc[k] = match last_dc[k].checked_add(diff) {
                                    Some(v) => v,
                                    None => return fail("bad DCT coefficient"),
                                };
                                block[0] = (last_dc[k] << scan.al) as i16;
                            } else if dc_refine {
                                if r.get(1) != 0 {
                                    block[0] |= p1 as i16;
                                }
                            } else if ac_first {
                                if eobrun > 0 {
                                    eobrun -= 1;
                                } else {
                                    let ac = ac_tbl[k].as_ref().unwrap();
                                    let mut i = scan.ss;
                                    while i <= scan.se {
                                        let sym = r.huff(ac)?;
                                        let (run, s) = ((sym >> 4) as u32, (sym & 15) as u32);
                                        if s != 0 {
                                            i += run as usize;
                                            let v = extend(r.get(s) as i32, s);
                                            block[NATURAL[i] as usize] = (v << scan.al) as i16;
                                        } else if run == 15 {
                                            i += 15;
                                        } else {
                                            eobrun = (1 << run) + r.get(run);
                                            eobrun -= 1;
                                            break;
                                        }
                                        i += 1;
                                    }
                                }
                            } else {
                                debug_assert!(ac_refine);
                                let ac = ac_tbl[k].as_ref().unwrap();
                                let mut i = scan.ss;
                                let correct = |coef: &mut i16, r: &mut Reader| {
                                    if r.get(1) != 0 && (*coef as i32 & p1) == 0 {
                                        *coef = coef.wrapping_add(if *coef >= 0 { p1 } else { m1 } as i16);
                                    }
                                };
                                if eobrun == 0 {
                                    while i <= scan.se {
                                        let sym = r.huff(ac)?;
                                        let (mut run, s) = ((sym >> 4) as i32, sym & 15);
                                        let mut newval = 0i32;
                                        if s != 0 {
                                            newval = if r.get(1) != 0 { p1 } else { m1 };
                                        } else if run != 15 {
                                            eobrun = (1 << run) + r.get(run as u32);
                                            break;
                                        }
                                        loop {
                                            let coef = &mut block[NATURAL[i] as usize];
                                            if *coef != 0 {
                                                correct(coef, r);
                                            } else {
                                                run -= 1;
                                                if run < 0 {
                                                    break;
                                                }
                                            }
                                            i += 1;
                                            if i > scan.se {
                                                break;
                                            }
                                        }
                                        if newval != 0 {
                                            block[NATURAL[i] as usize] = newval as i16;
                                        }
                                        i += 1;
                                    }
                                }
                                if eobrun > 0 {
                                    while i <= scan.se {
                                        let coef = &mut block[NATURAL[i] as usize];
                                        if *coef != 0 {
                                            correct(coef, r);
                                        }
                                        i += 1;
                                    }
                                    eobrun -= 1;
                                }
                            }
                        }
                    }
                }
            }
            if ri > 0 {
                to_go -= 1;
            }
        }
    }
    if r.eof && r.insufficient {
        return fail("image file is truncated");
    }
    Ok(())
}

// ------------------------------------------------------------------------------------------ IDCT

/// The post-IDCT `range_limit[x & RANGE_MASK]` table of `prepare_range_limit_table` (jdmaster.c).
fn post_idct(x: i32) -> u8 {
    let i = (x & 1023) as u32;
    if i < 128 {
        (i + 128) as u8
    } else if i < 512 {
        255
    } else if i < 896 {
        0
    } else {
        (i - 896) as u8
    }
}

const FIX_0_298631336: i64 = 2446;
const FIX_0_390180644: i64 = 3196;
const FIX_0_541196100: i64 = 4433;
const FIX_0_765366865: i64 = 6270;
const FIX_0_899976223: i64 = 7373;
const FIX_1_175875602: i64 = 9633;
const FIX_1_501321110: i64 = 12299;
const FIX_1_847759065: i64 = 15137;
const FIX_1_961570560: i64 = 16069;
const FIX_2_053119869: i64 = 16819;
const FIX_2_562915447: i64 = 20995;
const FIX_3_072711026: i64 = 25172;
const CONST_BITS: u32 = 13;
const PASS1_BITS: u32 = 2;

fn descale(x: i64, n: u32) -> i64 {
    (x + (1i64 << (n - 1))) >> n
}

/// The odd part shared by both passes; returns (tmp0, tmp1, tmp2, tmp3) of jidctint.c.
fn odd_part(t0: i64, t1: i64, t2: i64, t3: i64) -> (i64, i64, i64, i64) {
    let mut z1 = t0 + t3;
    let mut z2 = t1 + t2;
    let mut z3 = t0 + t2;
    let mut z4 = t1 + t3;
    let z5 = (z3 + z4) * FIX_1_175875602;
    let (t0, t1, t2, t3) = (
        t0 * FIX_0_298631336,
        t1 * FIX_2_053119869,
        t2 * FIX_3_072711026,
        t3 * FIX_1_501321110,
    );
    z1 *= -FIX_0_899976223;
    z2 *= -FIX_2_562915447;
    z3 *= -FIX_1_961570560;
    z4 *= -FIX_0_390180644;
    z3 += z5;
    z4 += z5;
    (t0 + z1 + z3, t1 + z2 + z4, t2 + z2 + z3, t3 + z1 + z4)
}

/// `jpeg_idct_islow`: dequantise and inverse-DCT one block into an 8x8 patch of `out`.
fn idct_islow(coef: &[i16], q: &[u16; 64], out: &mut [u8], stride: usize) {
    let mut ws = [0i32; 64];
    for col in 0..8 {
        let c = |row: usize| coef[row * 8 + col] as i64 * q[row * 8 + col] as i64;
        if (1..8).all(|row| coef[row * 8 + col] == 0) {
            let dc = (c(0) << PASS1_BITS) as i32;
            for row in 0..8 {
                ws[row * 8 + col] = dc;
            }
            continue;
        }
        let (z2, z3) = (c(2), c(6));
        let z1 = (z2 + z3) * FIX_0_541196100;
        let tmp2 = z1 + z3 * -FIX_1_847759065;
        let tmp3 = z1 + z2 * FIX_0_765366865;
        let (z2, z3) = (c(0), c(4));
        let tmp0 = (z2 + z3) << CONST_BITS;
        let tmp1 = (z2 - z3) << CONST_BITS;
        let (tmp10, tmp13, tmp11, tmp12) = (tmp0 + tmp3, tmp0 - tmp3, tmp1 + tmp2, tmp1 - tmp2);
        let (o0, o1, o2, o3) = odd_part(c(7), c(5), c(3), c(1));
        let sh = CONST_BITS - PASS1_BITS;
        let mut put = |row: usize, v: i64| ws[row * 8 + col] = descale(v, sh) as i32;
        put(0, tmp10 + o3);
        put(7, tmp10 - o3);
        put(1, tmp11 + o2);
        put(6, tmp11 - o2);
        put(2, tmp12 + o1);
        put(5, tmp12 - o1);
        put(3, tmp13 + o0);
        put(4, tmp13 - o0);
    }
    for row in 0..8 {
        let w = |i: usize| ws[row * 8 + i] as i64;
        let o = &mut out[row * stride..row * stride + 8];
        if (1..8).all(|i| ws[row * 8 + i] == 0) {
            let dc = post_idct(descale(w(0), PASS1_BITS + 3) as i32);
            o.fill(dc);
            continue;
        }
        let (z2, z3) = (w(2), w(6));
        let z1 = (z2 + z3) * FIX_0_541196100;
        let tmp2 = z1 + z3 * -FIX_1_847759065;
        let tmp3 = z1 + z2 * FIX_0_765366865;
        let tmp0 = (w(0) + w(4)) << CONST_BITS;
        let tmp1 = (w(0) - w(4)) << CONST_BITS;
        let (tmp10, tmp13, tmp11, tmp12) = (tmp0 + tmp3, tmp0 - tmp3, tmp1 + tmp2, tmp1 - tmp2);
        let (o0, o1, o2, o3) = odd_part(w(7), w(5), w(3), w(1));
        let sh = CONST_BITS + PASS1_BITS + 3;
        let mut put = |i: usize, v: i64| o[i] = post_idct(descale(v, sh) as i32);
        put(0, tmp10 + o3);
        put(7, tmp10 - o3);
        put(1, tmp11 + o2);
        put(6, tmp11 - o2);
        put(2, tmp12 + o1);
        put(5, tmp12 - o1);
        put(3, tmp13 + o0);
        put(4, tmp13 - o0);
    }
}

// ------------------------------------------------------------------------------------------ upsampling

#[derive(Clone, Copy)]
enum Up {
    Full,
    H2v1Fancy,
    H2v1Box,
    H1v2Fancy,
    H2v2Fancy,
    H2v2Box,
    Int { hx: usize, vx: usize },
}

struct Plane {
    data: Vec<u8>,
    stride: usize,
    ds_w: usize,
    ds_h: usize,
    up: Up,
}

impl Plane {
    fn row(&self, y: usize) -> &[u8] {
        &self.data[y * self.stride..y * self.stride + self.ds_w]
    }

    /// Row `y` of the full-size component into `out` (at least `ds_w * h-expansion` long): `jdsample.c`.
    /// Rows outside the component repeat its first / last real row, as `jdmainct.c` arranges.
    fn upsample_row(&self, y: usize, out: &mut [u8]) {
        let near = |r: isize| self.row(r.clamp(0, self.ds_h as isize - 1) as usize);
        match self.up {
            Up::Full => out[..self.ds_w].copy_from_slice(self.row(y)),
            Up::H2v1Box => {
                for (x, &v) in self.row(y).iter().enumerate() {
                    out[2 * x] = v;
                    out[2 * x + 1] = v;
                }
            }
            Up::H2v1Fancy => {
                let inp = self.row(y);
                let n = self.ds_w;
                out[0] = inp[0];
                out[1] = ((inp[0] as i32 * 3 + inp[1] as i32 + 2) >> 2) as u8;
                for x in 1..n - 1 {
                    let v = inp[x] as i32 * 3;
                    out[2 * x] = ((v + inp[x - 1] as i32 + 1) >> 2) as u8;
                    out[2 * x + 1] = ((v + inp[x + 1] as i32 + 2) >> 2) as u8;
                }
                out[2 * n - 2] = ((inp[n - 1] as i32 * 3 + inp[n - 2] as i32 + 1) >> 2) as u8;
                out[2 * n - 1] = inp[n - 1];
            }
            Up::H1v2Fancy => {
                let (inrow, v) = ((y / 2) as isize, y & 1);
                let (a, b, bias) = if v == 0 {
                    (near(inrow), near(inrow - 1), 1)
                } else {
                    (near(inrow), near(inrow + 1), 2)
                };
                for x in 0..self.ds_w {
                    out[x] = ((a[x] as i32 * 3 + b[x] as i32 + bias) >> 2) as u8;
                }
            }
            Up::H2v2Box => {
                for (x, &v) in self.row(y / 2).iter().enumerate() {
                    out[2 * x] = v;
                    out[2 * x + 1] = v;
                }
            }
            Up::H2v2Fancy => {
                let inrow = (y / 2) as isize;
                let (a, b) = (near(inrow), near(if y & 1 == 0 { inrow - 1 } else { inrow + 1 }));
                let n = self.ds_w;
                let col = |x: usize| a[x] as i32 * 3 + b[x] as i32;
                let mut this = col(0);
                let mut next = col(1);
                out[0] = ((this * 4 + 8) >> 4) as u8;
                out[1] = ((this * 3 + next + 7) >> 4) as u8;
                let mut last = std::mem::replace(&mut this, next);
                for x in 1..n - 1 {
                    next = col(x + 1);
                    out[2 * x] = ((this * 3 + last + 8) >> 4) as u8;
                    out[2 * x + 1] = ((this * 3 + next + 7) >> 4) as u8;
                    last = this;
                    this = next;
                }
                out[2 * n - 2] = ((this * 3 + last + 8) >> 4) as u8;
                out[2 * n - 1] = ((this * 4 + 7) >> 4) as u8;
            }
            Up::Int { hx, vx } => {
                for (x, &v) in self.row(y / vx).iter().enumerate() {
                    out[x * hx..(x + 1) * hx].fill(v);
                }
            }
        }
    }

    /// Width of the buffer `upsample_row` writes into.
    fn out_len(&self) -> usize {
        match self.up {
            Up::Full => self.ds_w,
            Up::H2v1Fancy | Up::H2v1Box | Up::H2v2Fancy | Up::H2v2Box => 2 * self.ds_w,
            Up::H1v2Fancy => self.ds_w,
            Up::Int { hx, .. } => hx * self.ds_w,
        }
    }
}

/// `_jinit_upsampler`: pick the method for one component (scale 1, `do_fancy_upsampling` on).
fn pick_upsampler(c: &Component, max_h: usize, max_v: usize) -> Result<Up> {
    let (h, v) = (c.h, c.v);
    Ok(if h == max_h && v == max_v {
        Up::Full
    } else if h * 2 == max_h && v == max_v {
        if c.ds_w > 2 { Up::H2v1Fancy } else { Up::H2v1Box }
    } else if h == max_h && v * 2 == max_v {
        Up::H1v2Fancy
    } else if h * 2 == max_h && v * 2 == max_v {
        if c.ds_w > 2 { Up::H2v2Fancy } else { Up::H2v2Box }
    } else if max_h.is_multiple_of(h) && max_v.is_multiple_of(v) {
        Up::Int {
            hx: max_h / h,
            vx: max_v / v,
        }
    } else {
        return fail("fractional sampling is not implemented");
    })
}

// ------------------------------------------------------------------------------------------ driver

#[derive(PartialEq)]
enum Space {
    Gray,
    YCbCr,
    Rgb,
}

fn be16(d: &[u8], at: usize) -> Result<usize> {
    match d.get(at..at + 2) {
        Some(b) => Ok(((b[0] as usize) << 8) | b[1] as usize),
        None => fail("truncated JPEG header"),
    }
}

/// Decodes a JPEG exactly as Pillow 12.1.1 (libjpeg-turbo 3.1.3, default settings) does for
/// `Image.open(...).load()` in mode L or RGB.
pub fn decode(bytes: &[u8]) -> Result<Jpeg> {
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return fail("not a JPEG file");
    }
    let mut r = Reader {
        d: bytes,
        pos: 2,
        buf: 0,
        bits: 0,
        marker: None,
        eof: false,
        insufficient: false,
    };
    let mut tables = Tables {
        dc: [None, None, None, None],
        ac: [None, None, None, None],
        quant: [None; 4],
        restart_interval: 0,
    };
    let mut frame: Option<Frame> = None;
    let (mut saw_jfif, mut adobe, mut exif) = (false, None::<u8>, None::<Vec<u8>>);
    let mut scans = 0;
    loop {
        let m = match r.marker.take() {
            Some(m) => m,
            None => match r.next_marker() {
                Some(m) => m,
                None => break,
            },
        };
        match m {
            0xD9 => break,
            0x01 | 0xD0..=0xD7 => continue,
            0xD8 => return fail("duplicate SOI"),
            _ => {}
        }
        let len = be16(bytes, r.pos)?;
        if len < 2 || r.pos + len > bytes.len() {
            return fail("truncated JPEG segment");
        }
        let seg = &bytes[r.pos + 2..r.pos + len];
        r.pos += len;
        match m {
            0xC0..=0xC2 => {
                if frame.is_some() {
                    return fail("duplicate SOF");
                }
                if seg.len() < 6 || seg[0] != 8 {
                    return fail("unsupported JPEG precision");
                }
                let (height, width, n) = (be16(seg, 1)?, be16(seg, 3)?, seg[5] as usize);
                if height == 0 || width == 0 || n == 0 || seg.len() != 6 + 3 * n {
                    return fail("bad SOF");
                }
                if n != 1 && n != 3 {
                    return fail("unsupported JPEG component count");
                }
                check_pixel_limit(width, height)?;
                let mut comps = Vec::new();
                for i in 0..n {
                    let (id, hv, tq) = (seg[6 + 3 * i], seg[7 + 3 * i], seg[8 + 3 * i] as usize);
                    let (h, v) = ((hv >> 4) as usize, (hv & 15) as usize);
                    if !(1..=4).contains(&h) || !(1..=4).contains(&v) || tq > 3 {
                        return fail("bad sampling factors");
                    }
                    comps.push((id, h, v, tq));
                }
                let max_h = comps.iter().map(|c| c.1).max().unwrap();
                let max_v = comps.iter().map(|c| c.2).max().unwrap();
                let mcus_x = width.div_ceil(max_h * 8);
                let mcus_y = height.div_ceil(max_v * 8);
                let comps = comps
                    .into_iter()
                    .map(|(id, h, v, tq)| {
                        let (bw, bh) = (mcus_x * h, mcus_y * v);
                        Ok(Component {
                            id,
                            h,
                            v,
                            tq,
                            wib: (width * h).div_ceil(max_h * 8),
                            hib: (height * v).div_ceil(max_v * 8),
                            bw,
                            ds_w: (width * h).div_ceil(max_h),
                            ds_h: (height * v).div_ceil(max_v),
                            coefs: vec![0; buffer_len(bw, bh, 64)?],
                            quant: None,
                            coef_bits: [-1; 10],
                        })
                    })
                    .collect::<Result<Vec<_>>>()?;
                frame = Some(Frame {
                    width,
                    height,
                    progressive: m == 0xC2,
                    comps,
                    max_h,
                    max_v,
                    mcus_x,
                    mcus_y,
                });
            }
            0xC3 | 0xC5..=0xCF if m != 0xC8 && m != 0xCC => return fail("unsupported JPEG coding process"),
            0xC4 => {
                let mut p = 0;
                while p < seg.len() {
                    let idx = seg[p];
                    let bits = seg.get(p + 1..p + 17).ok_or_else(|| Error::Decode("bad DHT".into()))?;
                    let mut b = [0u8; 17];
                    b[1..].copy_from_slice(bits);
                    let count: usize = bits.iter().map(|&x| x as usize).sum();
                    let vals = seg
                        .get(p + 17..p + 17 + count)
                        .ok_or_else(|| Error::Decode("bad DHT".into()))?;
                    if count > 256 || (idx & 0x0F) > 3 {
                        return fail("bad DHT");
                    }
                    let spec = HuffSpec {
                        bits: b,
                        vals: vals.to_vec(),
                    };
                    if idx & 0x10 != 0 {
                        tables.ac[(idx & 15) as usize] = Some(spec);
                    } else {
                        tables.dc[(idx & 15) as usize] = Some(spec);
                    }
                    p += 17 + count;
                }
            }
            0xDB => {
                let mut p = 0;
                while p < seg.len() {
                    let (prec, tq) = ((seg[p] >> 4) as usize, (seg[p] & 15) as usize);
                    if tq > 3 || prec > 1 {
                        return fail("bad DQT");
                    }
                    let size = 64 * (prec + 1);
                    let vals = seg
                        .get(p + 1..p + 1 + size)
                        .ok_or_else(|| Error::Decode("bad DQT".into()))?;
                    let mut q = [0u16; 64];
                    for i in 0..64 {
                        q[NATURAL[i] as usize] = if prec == 1 {
                            ((vals[2 * i] as u16) << 8) | vals[2 * i + 1] as u16
                        } else {
                            vals[i] as u16
                        };
                    }
                    tables.quant[tq] = Some(q);
                    p += 1 + size;
                }
            }
            0xDD => {
                if seg.len() != 2 {
                    return fail("bad DRI");
                }
                tables.restart_interval = be16(seg, 0)?;
            }
            0xE0 if seg.len() >= 14 && seg.starts_with(b"JFIF\0") => saw_jfif = true,
            0xEE if seg.len() >= 12 && seg.starts_with(b"Adobe") => adobe = Some(seg[11]),
            0xE1 if exif.is_none() && seg.starts_with(b"Exif\0\0") => exif = Some(seg.to_vec()),
            0xE0..=0xEF | 0xFE | 0xDC | 0xCC => {}
            0xDA => {
                let Some(f) = frame.as_mut() else {
                    return fail("SOS before SOF");
                };
                let n = *seg.first().unwrap_or(&0) as usize;
                if !(1..=4).contains(&n) || seg.len() != 1 + 2 * n + 3 {
                    return fail("bad SOS");
                }
                let mut comps: Vec<ScanComp> = Vec::new();
                for i in 0..n {
                    let (cid, t) = (seg[1 + 2 * i], seg[2 + 2 * i]);
                    let Some(ci) = f.comps.iter().position(|c| c.id == cid) else {
                        return fail("bad component id in SOS");
                    };
                    if comps.iter().any(|c| c.ci == ci) {
                        return fail("repeated component in SOS");
                    }
                    comps.push(ScanComp {
                        ci,
                        dc: (t >> 4) as usize,
                        ac: (t & 15) as usize,
                    });
                }
                let scan = Scan {
                    comps,
                    ss: seg[1 + 2 * n] as usize,
                    se: seg[2 + 2 * n] as usize,
                    ah: (seg[3 + 2 * n] >> 4) as u32,
                    al: (seg[3 + 2 * n] & 15) as u32,
                };
                for sc in &scan.comps {
                    let c = &mut f.comps[sc.ci];
                    if c.quant.is_none() {
                        c.quant =
                            Some(tables.quant[c.tq].ok_or_else(|| Error::Decode("missing quantization table".into()))?);
                    }
                }
                r.bits = 0;
                r.buf = 0;
                r.insufficient = false;
                r.eof = false;
                decode_scan(&mut r, f, &tables, &scan)?;
                scans += 1;
            }
            _ => return fail("unknown JPEG marker"),
        }
    }
    let Some(f) = frame else {
        return fail("no SOF in JPEG");
    };
    if scans == 0 || f.comps.iter().any(|c| c.quant.is_none()) {
        return fail("JPEG has no image data for every component");
    }
    if f.progressive {
        // libjpeg's block smoothing would change the output of incompletely coded progressive files.
        let known = f.comps.iter().all(|c| c.coef_bits[0] >= 0);
        let nonzero = f.comps.iter().any(|c| {
            let q = c.quant.as_ref().unwrap();
            [0, 1, 8, 16, 9, 2, 3, 10, 17, 24].iter().all(|&i| q[i] != 0)
        });
        if known && nonzero && f.comps.iter().any(|c| c.coef_bits[1..].iter().any(|&b| b != 0)) {
            return fail("incomplete progressive JPEG (block smoothing is not ported)");
        }
    }
    assemble(f, saw_jfif, adobe, exif)
}

fn assemble(f: Frame, saw_jfif: bool, adobe: Option<u8>, exif: Option<Vec<u8>>) -> Result<Jpeg> {
    // default_decompress_parms: guess the colour space of the file.
    let space = if f.comps.len() == 1 {
        Space::Gray
    } else if saw_jfif {
        Space::YCbCr
    } else if let Some(t) = adobe {
        if t == 0 { Space::Rgb } else { Space::YCbCr }
    } else {
        let ids = [f.comps[0].id, f.comps[1].id, f.comps[2].id];
        if ids == *b"RGB" { Space::Rgb } else { Space::YCbCr }
    };
    let (w, h) = (f.width, f.height);
    let mut planes = Vec::new();
    for c in &f.comps {
        let stride = c.wib * 8;
        let mut data = vec![0u8; buffer_len(stride, c.hib, 8)?];
        let q = c.quant.as_ref().unwrap();
        for by in 0..c.hib {
            for bx in 0..c.wib {
                let at = (by * c.bw + bx) * 64;
                idct_islow(&c.coefs[at..at + 64], q, &mut data[by * 8 * stride + bx * 8..], stride);
            }
        }
        planes.push(Plane {
            data,
            stride,
            ds_w: c.ds_w,
            ds_h: c.ds_h,
            up: pick_upsampler(c, f.max_h, f.max_v)?,
        });
    }
    // build_ycc_rgb_table (jdcolor.c), 16-bit fixed point
    let (mut cr_r, mut cb_b) = ([0i32; 256], [0i32; 256]);
    let (mut cr_g, mut cb_g) = ([0i64; 256], [0i64; 256]);
    for i in 0..256usize {
        let x = i as i64 - 128;
        cr_r[i] = ((91881 * x + 32768) >> 16) as i32;
        cb_b[i] = ((116130 * x + 32768) >> 16) as i32;
        cr_g[i] = -46802 * x;
        cb_g[i] = -22554 * x + 32768;
    }
    let channels = planes.len();
    let mut data = vec![0u8; buffer_len(w, h, channels)?];
    let mut bufs: Vec<Vec<u8>> = planes.iter().map(|p| vec![0u8; p.out_len().max(w)]).collect();
    for y in 0..h {
        for (p, b) in planes.iter().zip(bufs.iter_mut()) {
            p.upsample_row(y, b);
        }
        let out = &mut data[y * w * channels..(y + 1) * w * channels];
        match (channels, &space) {
            (1, _) => out.copy_from_slice(&bufs[0][..w]),
            (_, Space::Rgb) => {
                for x in 0..w {
                    out[3 * x] = bufs[0][x];
                    out[3 * x + 1] = bufs[1][x];
                    out[3 * x + 2] = bufs[2][x];
                }
            }
            _ => {
                for x in 0..w {
                    let (yy, cb, cr) = (bufs[0][x] as i32, bufs[1][x] as usize, bufs[2][x] as usize);
                    out[3 * x] = (yy + cr_r[cr]).clamp(0, 255) as u8;
                    out[3 * x + 1] = (yy + ((cb_g[cb] + cr_g[cr]) >> 16) as i32).clamp(0, 255) as u8;
                    out[3 * x + 2] = (yy + cb_b[cb]).clamp(0, 255) as u8;
                }
            }
        }
    }
    Ok(Jpeg {
        width: w,
        height: h,
        channels,
        data,
        exif,
    })
}
