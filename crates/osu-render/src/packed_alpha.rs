//! Font page alpha, run-length packed row by row (PackBits). A page is mostly empty or solid, so it takes about a
//! quarter of its size, and cutting a glyph unpacks only the glyph's own rows (microseconds, against the milliseconds
//! of decoding the page's PNG again).

pub(crate) struct PackedAlpha {
    width: usize,
    /// Where each row starts in `data`, plus the end of the last one.
    rows: Box<[u32]>,
    data: Box<[u8]>,
}

impl PackedAlpha {
    pub(crate) fn new(width: usize, alpha: impl Iterator<Item = u8>) -> PackedAlpha {
        let mut rows = vec![0u32];
        let mut data = Vec::new();
        let mut row = Vec::with_capacity(width);
        for a in alpha {
            row.push(a);
            if row.len() == width {
                pack_row(&row, &mut data);
                rows.push(data.len() as u32);
                row.clear();
            }
        }
        debug_assert!(row.is_empty(), "a page is whole rows");
        PackedAlpha { width, rows: rows.into(), data: data.into() }
    }

    /// Unpacks row `y` into `out` (cleared first).
    pub(crate) fn row(&self, y: usize, out: &mut Vec<u8>) {
        out.clear();
        let mut p = &self.data[self.rows[y] as usize..self.rows[y + 1] as usize];
        while let [n, rest @ ..] = p {
            let n = *n as usize;
            if n < 128 {
                out.extend_from_slice(&rest[..=n]);
                p = &rest[n + 1..];
            } else {
                out.resize(out.len() + n - 125, rest[0]);
                p = &rest[1..];
            }
        }
        debug_assert_eq!(out.len(), self.width);
    }

    /// The whole page as white RGBA pixels.
    pub(crate) fn white(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.width * (self.rows.len() - 1) * 4);
        let mut row = Vec::with_capacity(self.width);
        for y in 0..self.rows.len() - 1 {
            self.row(y, &mut row);
            out.extend(row.iter().flat_map(|&a| [255, 255, 255, a]));
        }
        out
    }

    #[cfg(test)]
    pub(crate) fn stored_bytes(&self) -> usize {
        self.data.len() + self.rows.len() * 4
    }
}

/// `0..=127`: that many plus one bytes follow as they are. `128..=255`: the next byte repeats 3 to 130 times.
fn pack_row(row: &[u8], out: &mut Vec<u8>) {
    let flush = |plain: &[u8], out: &mut Vec<u8>| {
        for part in plain.chunks(128) {
            out.push(part.len() as u8 - 1);
            out.extend_from_slice(part);
        }
    };
    let (mut i, mut plain) = (0, 0);
    while i < row.len() {
        let run = row[i..].iter().take(130).take_while(|&&a| a == row[i]).count();
        if run >= 3 {
            flush(&row[plain..i], out);
            out.extend([run as u8 + 125, row[i]]);
            plain = i + run;
        }
        i += run;
    }
    flush(&row[plain..], out);
}

#[test]
fn rows_come_back_exactly() {
    let mut seed = 7u32;
    let mut next = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 24) as u8
    };
    for width in [1usize, 2, 3, 127, 128, 129, 130, 131, 260, 1020] {
        let mut alpha = Vec::new();
        for y in 0..6 {
            for x in 0..width {
                // empty, solid, noise, short runs, long runs with a break, alternating
                alpha.push(match y { 0 => 0, 1 => 255, 2 => next(), 3 => (x / 2) as u8, 4 => u8::from(x % 200 == 199), _ => (x % 2) as u8 });
            }
        }
        let packed = PackedAlpha::new(width, alpha.iter().copied());
        let mut row = Vec::new();
        for (y, want) in alpha.chunks(width).enumerate() {
            packed.row(y, &mut row);
            assert_eq!(row, want, "width {width} row {y}");
        }
    }
}
