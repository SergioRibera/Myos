//! Fewer triangles for the equipment: edges are collapsed in order of the
//! error they add (quadric error metric), and corners get their normals back
//! from the faces around them.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use myos_motion::math::{Vec3, cross, dot, normalize, sub};

type Point = [f64; 3];

fn wide(p: Vec3) -> Point {
    p.map(f64::from)
}

fn narrow(p: Point) -> Vec3 {
    p.map(|part| part as f32)
}

/// Squared distance to a set of planes, as the upper half of a 4x4 matrix.
#[derive(Debug, Clone, Copy, Default)]
struct Quadric([f64; 10]);

impl Quadric {
    fn plane(n: Point, d: f64, weight: f64) -> Self {
        let [a, b, c] = n;
        Self(
            [
                a * a,
                a * b,
                a * c,
                a * d,
                b * b,
                b * c,
                b * d,
                c * c,
                c * d,
                d * d,
            ]
            .map(|part| part * weight),
        )
    }

    fn add(&mut self, other: &Self) {
        for (sum, part) in self.0.iter_mut().zip(other.0) {
            *sum += part;
        }
    }

    fn error(&self, [x, y, z]: Point) -> f64 {
        let q = &self.0;
        q[0] * x * x
            + 2. * q[1] * x * y
            + 2. * q[2] * x * z
            + 2. * q[3] * x
            + q[4] * y * y
            + 2. * q[5] * y * z
            + 2. * q[6] * y
            + q[7] * z * z
            + 2. * q[8] * z
            + q[9]
    }

    /// The point with the least error, when the planes meet in one.
    #[expect(
        clippy::suspicious_operation_groupings,
        reason = "cofactors of a symmetric matrix"
    )]
    fn best(&self) -> Option<Point> {
        let q = &self.0;
        let (a, b, c, d, e, f) = (q[0], q[1], q[2], q[4], q[5], q[7]);
        let (co0, co1, co2) = (d * f - e * e, c * e - b * f, b * e - c * d);
        let determinant = a * co0 + b * co1 + c * co2;
        let size = (a + d + f) / 3.;
        if determinant.abs() < 1e-4 * size * size * size {
            return None;
        }
        let r = [-q[3], -q[6], -q[8]];
        let (co4, co5, co8) = (a * f - c * c, b * c - a * e, a * d - b * b);
        Some([
            (co0 * r[0] + co1 * r[1] + co2 * r[2]) / determinant,
            (co1 * r[0] + co4 * r[1] + co5 * r[2]) / determinant,
            (co2 * r[0] + co5 * r[1] + co8 * r[2]) / determinant,
        ])
    }
}

/// A closed surface: points shared by every face around them.
#[derive(Debug, Default)]
pub(crate) struct Surface {
    pub(crate) points: Vec<Vec3>,
    pub(crate) triangles: Vec<[usize; 3]>,
}

fn normal([a, b, c]: [Vec3; 3]) -> Vec3 {
    cross(sub(b, a), sub(c, a))
}

impl Surface {
    /// Join the corners that are in the same place.
    pub(crate) fn weld(positions: &[Vec3], triangles: &[[usize; 3]]) -> Self {
        let mut surface = Self::default();
        let mut seen: HashMap<[i64; 3], usize> = HashMap::new();
        let places: Vec<usize> = positions
            .iter()
            .map(|&position| {
                let key = position.map(|part| (f64::from(part) * 1e5).round() as i64);
                *seen.entry(key).or_insert_with(|| {
                    surface.points.push(position);
                    surface.points.len() - 1
                })
            })
            .collect();
        surface.triangles = triangles
            .iter()
            .map(|corners| corners.map(|corner| places[corner]))
            .filter(|[a, b, c]| a != b && b != c && a != c)
            .collect();
        surface
    }

    fn corners(&self, triangle: [usize; 3]) -> [Vec3; 3] {
        triangle.map(|corner| self.points[corner])
    }

    /// Collapse edges while the surface moves less than `tolerance` metres.
    pub(crate) fn simplify(&mut self, tolerance: f64) {
        let mut quadrics = vec![Quadric::default(); self.points.len()];
        let mut around: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); self.points.len()];
        for (index, &triangle) in self.triangles.iter().enumerate() {
            let corners = self.corners(triangle);
            let n = wide(normalize(normal(corners)));
            let p = wide(corners[0]);
            let plane = Quadric::plane(n, -(n[0] * p[0] + n[1] * p[1] + n[2] * p[2]), 1.);
            for corner in triangle {
                quadrics[corner].add(&plane);
                around[corner].insert(index);
            }
        }
        let mut alive = vec![true; self.triangles.len()];
        // Errors as ordered bits, then the edge: the same input always
        // collapses in the same order.
        let mut queue: BTreeMap<(u64, usize, usize), Point> = BTreeMap::new();
        let mut costs: HashMap<(usize, usize), u64> = HashMap::new();
        let limit = tolerance * tolerance;
        let candidate = |quadrics: &[Quadric], points: &[Vec3], a: usize, b: usize| {
            let mut sum = quadrics[a];
            sum.add(&quadrics[b]);
            let (pa, pb) = (wide(points[a]), wide(points[b]));
            let middle: Point = std::array::from_fn(|i| f64::midpoint(pa[i], pb[i]));
            let length = (0..3).map(|i| (pa[i] - pb[i]).powi(2)).sum::<f64>();
            let near = |p: &Point| {
                (0..3).map(|i| (p[i] - middle[i]).powi(2)).sum::<f64>() < length.max(1e-12)
            };
            let (error, place) = [Some(pa), Some(pb), Some(middle), sum.best().filter(near)]
                .into_iter()
                .flatten()
                .map(|p| (sum.error(p).max(0.), p))
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .unwrap_or((f64::INFINITY, middle));
            // Among flat neighbours the shortest edge goes first.
            (error + length * 1e-9, place)
        };
        let edges: BTreeSet<(usize, usize)> = self
            .triangles
            .iter()
            .flat_map(|&[a, b, c]| [(a, b), (b, c), (c, a)])
            .map(|(a, b)| (a.min(b), a.max(b)))
            .collect();
        for (a, b) in edges {
            let (error, place) = candidate(&quadrics, &self.points, a, b);
            costs.insert((a, b), error.to_bits());
            queue.insert((error.to_bits(), a, b), place);
        }
        while let Some(((bits, a, b), place)) = queue.pop_first() {
            costs.remove(&(a, b));
            if f64::from_bits(bits) > limit {
                break;
            }
            let shared: Vec<usize> = around[a].intersection(&around[b]).copied().collect();
            if shared.len() != 2 || !self.keeps_shape(&around, &shared, (a, b), narrow(place)) {
                continue;
            }
            for &index in &shared {
                alive[index] = false;
                for corner in self.triangles[index] {
                    around[corner].remove(&index);
                }
            }
            self.points[a] = narrow(place);
            let moved = std::mem::take(&mut around[b]);
            for index in moved {
                for corner in &mut self.triangles[index] {
                    if *corner == b {
                        *corner = a;
                    }
                }
                around[a].insert(index);
            }
            let other = quadrics[b];
            quadrics[a].add(&other);

            let stale: Vec<(usize, usize)> = costs
                .keys()
                .filter(|&&(x, y)| x == a || y == a || x == b || y == b)
                .copied()
                .collect();
            for edge in stale {
                if let Some(bits) = costs.remove(&edge) {
                    queue.remove(&(bits, edge.0, edge.1));
                }
            }
            let neighbours: BTreeSet<usize> = around[a]
                .iter()
                .flat_map(|&index| self.triangles[index])
                .filter(|&corner| corner != a)
                .collect();
            for other in neighbours {
                let edge = (a.min(other), a.max(other));
                let (error, place) = candidate(&quadrics, &self.points, edge.0, edge.1);
                costs.insert(edge, error.to_bits());
                queue.insert((error.to_bits(), edge.0, edge.1), place);
            }
        }
        let mut alive = alive.into_iter();
        self.triangles.retain(|_| alive.next().unwrap_or(false));
    }

    /// Whether joining `a` and `b` at `place` turns no face over and pinches
    /// nothing.
    fn keeps_shape(
        &self,
        around: &[BTreeSet<usize>],
        shared: &[usize],
        (a, b): (usize, usize),
        place: Vec3,
    ) -> bool {
        let neighbours = |corner: usize| -> BTreeSet<usize> {
            around[corner]
                .iter()
                .flat_map(|&index| self.triangles[index])
                .filter(|&other| other != a && other != b)
                .collect()
        };
        if neighbours(a).intersection(&neighbours(b)).count() != 2 {
            return false;
        }
        around[a]
            .union(&around[b])
            .filter(|index| !shared.contains(index))
            .all(|&index| {
                let triangle = self.triangles[index];
                let before = normalize(normal(self.corners(triangle)));
                let after = normal(triangle.map(|corner| {
                    if corner == a || corner == b {
                        place
                    } else {
                        self.points[corner]
                    }
                }));
                dot(before, normalize(after)) > 0.5
            })
    }

    /// Corners with normals: faces that meet at less than `crease` share a
    /// smooth normal, sharper edges stay sharp. Returns positions, normals
    /// and triangles over them.
    pub(crate) fn shaded(&self, crease: f32) -> (Vec<(Vec3, Vec3)>, Vec<[usize; 3]>) {
        let mut around: Vec<Vec<usize>> = vec![Vec::new(); self.points.len()];
        for (index, triangle) in self.triangles.iter().enumerate() {
            for &corner in triangle {
                around[corner].push(index);
            }
        }
        let faces: Vec<Vec3> = self
            .triangles
            .iter()
            .map(|&triangle| normal(self.corners(triangle)))
            .collect();
        let limit = crease.to_radians().cos();
        let mut corners: Vec<(Vec3, Vec3)> = Vec::new();
        let mut seen: HashMap<(usize, [i32; 3]), usize> = HashMap::new();
        let triangles = self
            .triangles
            .iter()
            .enumerate()
            .map(|(index, triangle)| {
                triangle.map(|corner| {
                    let own = normalize(faces[index]);
                    let mut sum = [0.; 3];
                    for &other in &around[corner] {
                        if dot(own, normalize(faces[other])) >= limit {
                            let angle = self.angle(other, corner);
                            for (sum, part) in sum.iter_mut().zip(normalize(faces[other])) {
                                *sum += part * angle;
                            }
                        }
                    }
                    let smooth = normalize(sum);
                    let key = (corner, smooth.map(|part| (part * 127.).round() as i32));
                    *seen.entry(key).or_insert_with(|| {
                        corners.push((self.points[corner], smooth));
                        corners.len() - 1
                    })
                })
            })
            .collect();
        (corners, triangles)
    }

    /// The weight of a face at one of its corners: how wide it opens there.
    fn angle(&self, face: usize, corner: usize) -> f32 {
        let triangle = self.triangles[face];
        let others: Vec<Vec3> = triangle
            .iter()
            .filter(|&&other| other != corner)
            .map(|&other| normalize(sub(self.points[other], self.points[corner])))
            .collect();
        // One minus the cosine grows with the angle and needs no arc cosine.
        1. - dot(others[0], others[1])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cube of `n` by `n` squares a side.
    fn cube(n: usize) -> Surface {
        let mut positions = Vec::new();
        let mut triangles = Vec::new();
        for axis in 0..3 {
            for side in [0., 1.] {
                for i in 0..n {
                    for j in 0..n {
                        let at = |i: usize, j: usize| {
                            let mut p = [0.; 3];
                            p[axis] = side;
                            p[(axis + 1) % 3] = i as f32 / n as f32;
                            p[(axis + 2) % 3] = j as f32 / n as f32;
                            p
                        };
                        let first = positions.len();
                        positions.extend([at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j + 1)]);
                        let [a, b, c, d] = std::array::from_fn(|k| first + k);
                        if side > 0. {
                            triangles.extend([[a, b, c], [a, c, d]]);
                        } else {
                            triangles.extend([[a, c, b], [a, d, c]]);
                        }
                    }
                }
            }
        }
        Surface::weld(&positions, &triangles)
    }

    fn volume(surface: &Surface) -> f32 {
        surface
            .triangles
            .iter()
            .map(|&triangle| {
                let [a, b, c] = surface.corners(triangle);
                dot(a, cross(b, c)) / 6.
            })
            .sum()
    }

    #[test]
    fn flat_faces_need_no_inner_corners() {
        let mut surface = cube(6);
        assert_eq!(surface.triangles.len(), 6 * 6 * 6 * 2);
        surface.simplify(1e-3);
        assert_eq!(surface.triangles.len(), 12);
        assert!((volume(&surface) - 1.).abs() < 1e-3);
        let (corners, _) = surface.shaded(40.);
        assert_eq!(corners.len(), 24);
        assert!(
            corners
                .iter()
                .all(|(_, n)| n.iter().any(|part| part.abs() > 0.999))
        );
    }
}
