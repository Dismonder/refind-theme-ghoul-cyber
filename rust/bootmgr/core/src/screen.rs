//! Choosing a graphics mode and the integer factor that fits the theme onto it.

/// Index of the mode to use for a theme made for `want` pixels: an exact match, else the mode
/// that shows the theme biggest (after the integer shrink of [`integer_scale`]); among equals the
/// one with the fewest pixels, so little of the screen stays black.
pub fn pick_mode(modes: &[(usize, usize)], want: (usize, usize)) -> Option<usize> {
    if let Some(i) = modes.iter().position(|m| *m == want) {
        return Some(i);
    }
    let shown = |m: &(usize, usize)| {
        let k = integer_scale(want, *m);
        (want.0 / k) * (want.1 / k)
    };
    modes
        .iter()
        .enumerate()
        .min_by_key(|(_, m)| (core::cmp::Reverse(shown(m)), m.0 * m.1))
        .map(|(i, _)| i)
}

/// Smallest integer `k >= 1` so that a theme of `theme` pixels shrunk by `k` fits `screen`.
/// A screen bigger than the theme gives 1 (the picture is centered, not stretched).
pub fn integer_scale(theme: (usize, usize), screen: (usize, usize)) -> usize {
    let fit = |t: usize, s: usize| t.div_ceil(s.max(1));
    fit(theme.0, screen.0).max(fit(theme.1, screen.1)).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODES: [(usize, usize); 5] = [
        (640, 480),
        (1920, 1080),
        (3840, 2160),
        (2560, 1600),
        (800, 600),
    ];

    #[test]
    fn exact_then_biggest_picture_then_least_black() {
        assert_eq!(pick_mode(&MODES, (3840, 2160)), Some(2));
        // Nothing fits exactly: 3840x2160 shows the 3000x1700 theme unshrunk.
        assert_eq!(pick_mode(&MODES, (3000, 1700)), Some(2));
        assert_eq!(
            pick_mode(&MODES, (1000, 1000)),
            Some(1),
            "smallest mode that needs no shrinking"
        );
        assert_eq!(
            pick_mode(&MODES, (100, 100)),
            Some(0),
            "everything is bigger: smallest"
        );
        assert_eq!(pick_mode(&[], (1, 1)), None);
        // A 4K theme on a card that only does up to 1080p-ish: the 16:9 mode wins over odd shapes.
        let small = [
            (640, 480),
            (2048, 2048),
            (1920, 1080),
            (2560, 1600),
            (1280, 720),
        ];
        assert_eq!(pick_mode(&small, (3840, 2160)), Some(2));
    }

    #[test]
    fn scale_factors() {
        assert_eq!(integer_scale((3840, 2160), (3840, 2160)), 1);
        assert_eq!(integer_scale((3840, 2160), (1920, 1080)), 2);
        assert_eq!(integer_scale((3840, 2160), (1366, 768)), 3);
        assert_eq!(integer_scale((3840, 2160), (2560, 1600)), 2);
        assert_eq!(
            integer_scale((1280, 720), (3840, 2160)),
            1,
            "bigger screen: no shrinking"
        );
        assert_eq!(
            integer_scale((10, 10), (0, 0)),
            10,
            "degenerate screen does not divide by zero"
        );
    }
}
