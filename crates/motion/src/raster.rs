//! A depth-buffered triangle filler.
//!
//! Every sample is one word: a zero sign bit, 17 bits of depth (more is
//! nearer), then the paint, then the light. The nearest surface wins with a
//! plain `max`, which the compiler turns into vector instructions (signed:
//! the x86-64 baseline has no unsigned comparison), and no colour is
//! computed until a sample is known to be visible.

/// Bits below the depth: two spare, four of paint, eight of light.
const DEPTH_MASK: i32 = 0x7fff_c000;
const PAINT_SHIFT: u32 = 8;
/// Paints times lights.
pub(crate) const COLOURS: usize = 1 << 12;

/// A corner on the sample grid.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Corner {
    /// Samples from the left edge.
    pub(crate) x: f32,
    /// Samples from the top edge.
    pub(crate) y: f32,
    /// 0 (far) to 1 (near).
    pub(crate) depth: f32,
    /// 1 (dark) to 254 (bright): the ends are room for rounding.
    pub(crate) light: f32,
}

/// The samples of a picture.
#[derive(Debug, Default)]
pub(crate) struct Samples {
    width: usize,
    height: usize,
    words: Vec<i32>,
    /// First and one past the last sample drawn, per row.
    rows: Vec<(u32, u32)>,
}

const UNTOUCHED: (u32, u32) = (u32::MAX, 0);

impl Samples {
    /// Empty a grid of `width` by `height`.
    pub(crate) fn clear(&mut self, width: usize, height: usize) {
        if (self.width, self.height) == (width, height) {
            for (row, words) in self
                .rows
                .iter_mut()
                .zip(self.words.chunks_exact_mut(width.max(1)))
            {
                if let Some(drawn) = words.get_mut(row.0 as usize..row.1 as usize) {
                    drawn.fill(0);
                }
                *row = UNTOUCHED;
            }
        } else {
            (self.width, self.height) = (width, height);
            self.words.clear();
            self.words.resize(width * height, 0);
            self.rows.clear();
            self.rows.resize(height, UNTOUCHED);
        }
    }

    /// Start from what `base` holds.
    pub(crate) fn restart(&mut self, base: &Self) {
        if (self.width, self.height) != (base.width, base.height) {
            self.clear(base.width, base.height);
        }
        let width = self.width.max(1);
        for (((row, words), from), source) in self
            .rows
            .iter_mut()
            .zip(self.words.chunks_exact_mut(width))
            .zip(&base.rows)
            .zip(base.words.chunks_exact(width))
        {
            let stale = row.0.min(from.0) as usize..row.1.max(from.1) as usize;
            if let (Some(words), Some(source)) = (words.get_mut(stale.clone()), source.get(stale)) {
                words.copy_from_slice(source);
            }
            *row = *from;
        }
    }

    /// A row's samples and the stretch of it that was drawn.
    pub(crate) fn row(&self, y: usize) -> (&[i32], std::ops::Range<usize>) {
        let (start, end) = self.rows.get(y).copied().unwrap_or(UNTOUCHED);
        (
            self.words
                .get(y * self.width..(y + 1) * self.width)
                .unwrap_or_default(),
            start.min(end) as usize..end as usize,
        )
    }

    /// Fill a triangle that faces the viewer; the others are skipped.
    pub(crate) fn fill(&mut self, corners: [Corner; 3], paint: i32) {
        let [a, b, c] = corners;
        // Rows go down, so a counter-clockwise triangle has a negative area.
        let area = (b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y);
        if area > -1e-3 {
            return;
        }
        let low = a.x.min(b.x).min(c.x);
        let high = a.x.max(b.x).max(c.x);
        // The first sample centre right of `low` is already past `high`:
        // most triangles of a small picture end here.
        if sample_after(low) >= sample_after(high).min(self.width as i32) {
            return;
        }

        let [mut top, mut middle, mut bottom] = corners;
        if middle.y < top.y {
            std::mem::swap(&mut top, &mut middle);
        }
        if bottom.y < top.y {
            std::mem::swap(&mut top, &mut bottom);
        }
        if bottom.y < middle.y {
            std::mem::swap(&mut middle, &mut bottom);
        }
        let first = sample_after(top.y).max(0);
        let bend = sample_after(middle.y);
        let last = sample_after(bottom.y).min(self.height as i32);
        if first >= last {
            return;
        }

        let inverse = 1. / area;
        let slope = |value: fn(&Corner) -> f32| {
            let (ab, ac) = (value(&b) - value(&a), value(&c) - value(&a));
            (
                (ab * (c.y - a.y) - ac * (b.y - a.y)) * inverse,
                (ac * (b.x - a.x) - ab * (c.x - a.x)) * inverse,
            )
        };
        let depth = Gradient::new(
            slope(|corner| corner.depth),
            corners.map(|c| c.depth),
            DEPTH_SCALE,
        );
        let light = Gradient::new(
            slope(|corner| corner.light),
            corners.map(|c| c.light),
            LIGHT_SCALE,
        );
        // The slopes of a sliver are too steep to be exact.
        let sliver = area > -SLIVER;

        // Each edge starts from its upper corner, so the two triangles that
        // share it agree on every row and leave neither gap nor overlap.
        let long = Edge::between(top, bottom);
        let upper = Edge::between(top, middle);
        let lower = Edge::between(middle, bottom);
        for y in first..last {
            let center = y as f32 + 0.5;
            let short = if y < bend { &upper } else { &lower };
            let (p, q) = (long.at(center), short.at(center));
            let (left, right) = if p < q { (p, q) } else { (q, p) };
            let start = sample_after(left).max(0) as usize;
            let end = sample_after(right).clamp(0, self.width as i32) as usize;
            if start >= end {
                continue;
            }
            let (dx, dy) = (start as f32 + 0.5 - a.x, center - a.y);
            let steps = if sliver { end - start - 1 } else { 0 };
            let (mut z, dz) = depth.span(a.depth, dx, dy, steps);
            let (mut l, dl) = light.span(a.light, dx, dy, steps);
            let row = y as usize;
            let Some(words) = self
                .words
                .get_mut(row * self.width + start..row * self.width + end)
            else {
                return;
            };
            for word in words {
                let sample = (z & DEPTH_MASK) | (paint << PAINT_SHIFT) | (l >> 16);
                *word = (*word).max(sample);
                z = z.wrapping_add(dz);
                l = l.wrapping_add(dl);
            }
            if let Some(drawn) = self.rows.get_mut(row) {
                drawn.0 = drawn.0.min(start as u32);
                drawn.1 = drawn.1.max(end as u32);
            }
        }
    }
}

/// The paint and light of a drawn sample, as an index into the colours.
pub(crate) const fn colour_index(sample: i32) -> usize {
    sample as usize & (COLOURS - 1)
}

/// Depth 1 leaves room above it for rounding.
const DEPTH_SCALE: f32 = 2_147_400_000.;
const LIGHT_SCALE: f32 = 65_536.;
/// Twice the area, in samples, below which a triangle is a sliver.
const SLIVER: f32 = 2.;

/// The index of the first sample whose centre is at or after `at`.
///
/// `f32::ceil` is a library call on the x86-64 baseline.
#[inline]
fn sample_after(at: f32) -> i32 {
    let at = at - 0.5;
    let whole = at as i32;
    whole + i32::from((whole as f32) < at)
}

/// How a value changes over a triangle, and the values it has on it.
struct Gradient {
    x: f32,
    y: f32,
    low: f32,
    high: f32,
    /// To fixed point.
    scale: f32,
    step: i32,
}

impl Gradient {
    fn new((x, y): (f32, f32), [a, b, c]: [f32; 3], scale: f32) -> Self {
        Self {
            x,
            y,
            low: a.min(b).min(c),
            high: a.max(b).max(c),
            scale,
            step: (x * scale) as i32,
        }
    }

    /// The value at the first sample of a row and its change per sample, in
    /// fixed point. Given how many `steps` a sliver's row has, both ends
    /// stay within the triangle's own values.
    #[inline]
    fn span(&self, origin: f32, dx: f32, dy: f32, steps: usize) -> (i32, i32) {
        let start = (origin + self.x * dx + self.y * dy)
            .max(self.low)
            .min(self.high);
        let step = if steps == 0 {
            self.step
        } else {
            let end = (start + self.x * steps as f32).max(self.low).min(self.high);
            ((end - start) / steps as f32 * self.scale) as i32
        };
        ((start * self.scale) as i32, step)
    }
}

/// A side of a triangle, from its upper corner.
struct Edge {
    x: f32,
    y: f32,
    slope: f32,
}

impl Edge {
    fn between(top: Corner, bottom: Corner) -> Self {
        let height = bottom.y - top.y;
        Self {
            x: top.x,
            y: top.y,
            slope: if height > 0. {
                (bottom.x - top.x) / height
            } else {
                0.
            },
        }
    }

    fn at(&self, y: f32) -> f32 {
        self.x + (y - self.y) * self.slope
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corner(x: f32, y: f32, depth: f32) -> Corner {
        Corner {
            x,
            y,
            depth,
            light: 100.,
        }
    }

    fn drawn(samples: &Samples) -> usize {
        samples.words.iter().filter(|&&word| word != 0).count()
    }

    #[test]
    fn neighbours_share_an_edge_without_gap_or_overlap() {
        let corners = [
            corner(1.3, 0.2, 0.5),
            corner(0.7, 15.1, 0.5),
            corner(17.9, 13.4, 0.5),
            corner(14.2, 2.6, 0.5),
        ];
        let mut one = Samples::default();
        one.clear(20, 16);
        one.fill([corners[0], corners[1], corners[2]], 1);
        let first = drawn(&one);
        one.clear(20, 16);
        one.fill([corners[0], corners[2], corners[3]], 2);
        let second = drawn(&one);
        one.fill([corners[0], corners[1], corners[2]], 1);
        assert!(first > 50 && second > 50);
        assert_eq!(drawn(&one), first + second);
    }

    #[test]
    fn the_nearest_surface_shows_whatever_the_order() {
        let near = [
            corner(0., 0., 0.8),
            corner(0., 9., 0.8),
            corner(9., 0., 0.8),
        ];
        let far = near.map(|c| Corner { depth: 0.3, ..c });
        for order in [[(near, 1), (far, 2)], [(far, 2), (near, 1)]] {
            let mut samples = Samples::default();
            samples.clear(8, 8);
            for (corners, paint) in order {
                samples.fill(corners, paint);
            }
            let (row, _) = samples.row(1);
            assert_eq!(colour_index(row[1]) >> 8, 1);
        }
    }

    #[test]
    fn faces_away_from_the_viewer_and_outside_the_picture_are_skipped() {
        let mut samples = Samples::default();
        samples.clear(8, 8);
        samples.fill(
            [
                corner(0., 0., 0.5),
                corner(9., 0., 0.5),
                corner(0., 9., 0.5),
            ],
            1,
        );
        assert_eq!(drawn(&samples), 0);
        samples.fill(
            [
                corner(-90., -90., 0.5),
                corner(-90., -20., 0.5),
                corner(-20., -90., 0.5),
            ],
            1,
        );
        assert_eq!(drawn(&samples), 0);
        // Larger than the picture: it fills it and nothing else.
        samples.fill(
            [
                corner(-90., -90., 0.5),
                corner(-90., 90., 0.5),
                corner(190., -90., 0.5),
            ],
            1,
        );
        assert_eq!(drawn(&samples), 64);
        samples.clear(8, 8);
        assert_eq!(drawn(&samples), 0);
    }
}
