//! One instant of a scene, posed, lit and drawn into pixels.

use std::f32::consts::FRAC_1_SQRT_2;
use std::sync::Arc;
use std::time::{Duration, Instant};

use myos_core::muscle::Muscle;

use crate::library::Scene;
use crate::math::{Affine, Vec3, camera, compose, direction, dot, normalize, point};
use crate::mesh::{Body, Clip, PropMaterial, Surface, Vertex};
use crate::raster::{COLOURS, Corner, Samples, colour_index};

/// An sRGB colour.
pub type Rgb = [u8; 3];

/// Samples across and down each pixel.
const GRID: usize = 2;
/// Metres in front of and behind the centre that keep their depth.
const REACH: f32 = 3.;
/// The light (irradiance) that reaches the top of the scale.
const BRIGHTEST: f32 = 4.;
/// Steps of the light scale.
const LIGHTS: usize = 256;
/// How much of a working muscle's colour shows through the clothes.
const THROUGH_FABRIC: f32 = 0.78;

/// What the scene is coloured with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paints {
    /// The body at rest.
    pub skin: Rgb,
    /// The training clothes.
    pub fabric: Rgb,
    /// The muscles that do the work.
    pub primary: Rgb,
    /// The muscles that help.
    pub secondary: Rgb,
    /// The equipment, in [`PropMaterial::ALL`] order.
    pub equipment: [Rgb; 5],
    /// The shadow on the floor and how dark it is at its middle (0 to 255).
    pub shadow: (Rgb, u8),
    /// Which muscles are painted [`Self::primary`].
    pub primary_muscles: Vec<Muscle>,
    /// Which muscles are painted [`Self::secondary`].
    pub secondary_muscles: Vec<Muscle>,
}

/// Rows of the colour table. Row 0 stays transparent: a sample nothing was
/// drawn on reads it.
#[derive(Clone, Copy)]
enum Paint {
    Skin = 1,
    Primary,
    Secondary,
    Fabric,
    FabricPrimary,
    FabricSecondary,
    /// The first of the five equipment materials.
    Equipment,
    Shadow = 12,
}

impl Paints {
    fn of(&self, surface: Surface) -> i32 {
        let works = |muscles: &[Muscle]| {
            surface
                .muscle
                .is_some_and(|muscle| muscles.contains(&muscle))
        };
        let paint = match (
            surface.fabric,
            works(&self.primary_muscles),
            works(&self.secondary_muscles),
        ) {
            (false, true, _) => Paint::Primary,
            (false, false, true) => Paint::Secondary,
            (false, false, false) => Paint::Skin,
            (true, true, _) => Paint::FabricPrimary,
            (true, false, true) => Paint::FabricSecondary,
            (true, false, false) => Paint::Fabric,
        };
        paint as i32
    }

    /// The colour of every paint under every light, premultiplied RGBA.
    fn table(&self) -> Vec<u32> {
        let mut table = vec![0; COLOURS];
        let through = |colour: Rgb| -> Rgb {
            std::array::from_fn(|i| {
                let (fabric, colour) = (f32::from(self.fabric[i]), f32::from(colour[i]));
                (fabric + (colour - fabric) * THROUGH_FABRIC) as u8
            })
        };
        let mut row = |paint: usize, colour: &dyn Fn(f32) -> [u8; 4]| {
            for (light, entry) in table[paint * LIGHTS..][..LIGHTS].iter_mut().enumerate() {
                *entry = u32::from_le_bytes(colour(light as f32 / 255.));
            }
        };
        for (paint, colour) in [
            (Paint::Skin, self.skin),
            (Paint::Primary, self.primary),
            (Paint::Secondary, self.secondary),
            (Paint::Fabric, self.fabric),
            (Paint::FabricPrimary, through(self.primary)),
            (Paint::FabricSecondary, through(self.secondary)),
        ] {
            row(paint as usize, &|light| lit(colour, light, 0.));
        }
        for (index, (&colour, material)) in self.equipment.iter().zip(PropMaterial::ALL).enumerate()
        {
            let shine = match material {
                PropMaterial::Steel => 0.35,
                PropMaterial::Frame | PropMaterial::Accent => 0.1,
                PropMaterial::Pad | PropMaterial::Rubber => 0.,
            };
            row(Paint::Equipment as usize + index, &|light| {
                lit(colour, light, shine)
            });
        }
        let (shadow, darkest) = self.shadow;
        row(Paint::Shadow as usize, &|light| {
            let alpha = f32::from(darkest) * light * light * (3. - 2. * light);
            let [r, g, b] = shadow.map(|part| (f32::from(part) * alpha / 255.) as u8);
            [r, g, b, alpha as u8]
        });
        table
    }
}

/// `colour` under `light` (0 to 1): what is in the shade is lit by the cool
/// surroundings, what is bright by the warm lamps.
fn lit(colour: Rgb, light: f32, shine: f32) -> [u8; 4] {
    let level = light * BRIGHTEST / std::f32::consts::PI;
    let warmth = (light * 1.6).min(1.);
    let tint = [
        0.94 + 0.08 * warmth,
        0.98 + 0.02 * warmth,
        1.1 - 0.12 * warmth,
    ];
    let gloss = shine * ((light - 0.45).max(0.) / 0.55).powi(2);
    let [r, g, b]: Rgb = std::array::from_fn(|i| {
        let linear = (f32::from(colour[i]) / 255.).powf(2.2);
        let out = linear * level * tint[i] + gloss;
        // Soft shoulder: highlights keep some of their colour.
        let out = if out > 0.7 {
            0.7 + 0.3 * (1. - (-(out - 0.7) / 0.3).exp())
        } else {
            out
        };
        (out.powf(1. / 2.2) * 255.).round() as u8
    });
    [r, g, b, 255]
}

/// Light on a surface that faces `n` (as the viewer sees it): the lamps stay
/// put while the scene turns under them.
#[inline]
fn light(n: Vec3) -> f32 {
    const LAMPS: [(Vec3, f32); 4] = [
        ([-0.565_69, FRAC_1_SQRT_2, 0.424_26], 2.15),
        ([0.685_99, 0.514_5, -0.514_5], 1.96),
        ([-0.557_09, 0.371_39, -0.742_78], 1.58),
        ([0.588_35, 0.196_12, 0.784_46], 0.31),
    ];
    let surroundings = 0.89 * (0.56 + 0.28 * n[1]);
    LAMPS.iter().fold(surroundings, |sum, &(from, power)| {
        sum + power * dot(from, n).max(0.)
    })
}

/// How the scene is looked at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// Turn about the vertical, degrees; 0 looks at the front.
    pub yaw: f32,
    /// Camera height above the horizon, degrees.
    pub pitch: f32,
    /// Width of the picture, pixels.
    pub width: usize,
    /// Height of the picture, pixels.
    pub height: usize,
}

/// What was drawn: the part of the view that is not empty.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Picture {
    /// Pixels from the left of the view.
    pub left: usize,
    /// Pixels from the top of the view.
    pub top: usize,
    /// Pixels across.
    pub width: usize,
    /// Pixels down.
    pub height: usize,
    /// Premultiplied RGBA, row by row.
    pub pixels: Vec<u8>,
}

/// Where the time of a frame went.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Timing {
    /// Posing, lighting and projecting.
    pub skin: Duration,
    /// Filling triangles.
    pub raster: Duration,
    /// Turning samples into pixels.
    pub resolve: Duration,
}

impl Timing {
    /// All of it.
    #[must_use]
    pub fn total(&self) -> Duration {
        self.skin + self.raster + self.resolve
    }
}

/// From metres as the viewer sees them to samples.
#[derive(Clone, Copy)]
struct Projection {
    scale: f32,
    x: f32,
    y: f32,
}

impl Projection {
    #[inline]
    fn corner(self, at: Vec3, light: f32) -> Corner {
        Corner {
            x: self.x + at[0] * self.scale,
            y: self.y - at[1] * self.scale,
            depth: (0.5 + at[2] / (2. * REACH)).clamp(0., 1.),
            light,
        }
    }

    #[inline]
    fn surface(self, at: Vec3, normal: Vec3) -> Corner {
        let level = light(normalize(normal)) * (255. / BRIGHTEST);
        self.corner(at, level.clamp(1., 254.))
    }
}

/// What the still part of a picture depends on.
#[derive(Debug, Clone)]
struct StillKey {
    view: View,
    clip: Arc<Clip>,
    body: Arc<Body>,
}

impl StillKey {
    fn is(&self, scene: &Scene, view: View) -> bool {
        self.view == view
            && Arc::ptr_eq(&self.clip, &scene.clip)
            && Arc::ptr_eq(&self.body, &scene.body)
    }
}

/// Draws scenes, keeping its buffers between frames.
#[derive(Debug, Default)]
pub struct Renderer {
    samples: Samples,
    /// What stands still, drawn once per view.
    still: Samples,
    still_of: Option<StillKey>,
    skin: Vec<Affine>,
    corners: Vec<Corner>,
    paints: Option<Paints>,
    colours: Vec<u32>,
}

impl Renderer {
    /// Draw `scene` at `seconds` (which wraps around).
    pub fn draw(
        &mut self,
        scene: &Scene,
        seconds: f32,
        view: View,
        paints: &Paints,
    ) -> (Picture, Timing) {
        if self.paints.as_ref() != Some(paints) {
            self.colours = paints.table();
            self.paints = Some(paints.clone());
        }
        let mut timing = Timing::default();
        let (width, height) = (view.width * GRID, view.height * GRID);
        let framing = scene.clip.framing;
        let turn = camera(view.yaw.to_radians(), view.pitch.to_radians());
        let look = compose(
            &turn,
            &[
                [1., 0., 0., -framing.center[0]],
                [0., 1., 0., -framing.center[1]],
                [0., 0., 1., -framing.center[2]],
            ],
        );
        let projection = Projection {
            scale: (width as f32 / (2. * framing.half[0]))
                .min(height as f32 / (2. * framing.half[1])),
            x: width as f32 / 2.,
            y: height as f32 / 2.,
        };

        if !self
            .still_of
            .as_ref()
            .is_some_and(|key| key.is(scene, view))
        {
            self.samples.clear(width, height);
            self.equipment(scene, seconds, &look, projection, true, &mut timing);
            let start = Instant::now();
            self.shadow(scene, &look, projection);
            std::mem::swap(&mut self.samples, &mut self.still);
            self.still_of = Some(StillKey {
                view,
                clip: Arc::clone(&scene.clip),
                body: Arc::clone(&scene.body),
            });
            timing.raster += start.elapsed();
        }

        let start = Instant::now();
        self.samples.restart(&self.still);
        timing.raster += start.elapsed();
        let start = Instant::now();
        scene.clip.pose(&scene.body, seconds, &mut self.skin);
        for bone in &mut self.skin {
            *bone = compose(&look, bone);
        }
        skin(&scene.body, &self.skin, projection, &mut self.corners);
        timing.skin += start.elapsed();
        let start = Instant::now();
        self.fill(&scene.body.triangles, &scene.body.runs, |surface| {
            paints.of(surface)
        });
        timing.raster += start.elapsed();
        self.equipment(scene, seconds, &look, projection, false, &mut timing);

        let start = Instant::now();
        let picture = self.resolve(view);
        timing.resolve += start.elapsed();
        (picture, timing)
    }

    /// Draw the equipment that stands still, or the rest.
    fn equipment(
        &mut self,
        scene: &Scene,
        seconds: f32,
        look: &Affine,
        projection: Projection,
        still: bool,
        timing: &mut Timing,
    ) {
        for (track, mesh) in scene.clip.props.iter().zip(&scene.props) {
            if track.stands_still() != still {
                continue;
            }
            let start = Instant::now();
            let place = compose(look, &scene.clip.place(track, seconds));
            self.corners.clear();
            self.corners.extend(mesh.vertices.iter().map(|vertex| {
                projection.surface(
                    point(&place, vertex.position),
                    direction(&place, vertex.normal),
                )
            }));
            timing.skin += start.elapsed();
            let start = Instant::now();
            self.fill(&mesh.triangles, &mesh.runs, |material| {
                Paint::Equipment as i32 + material as i32
            });
            timing.raster += start.elapsed();
        }
    }

    fn fill<K: Copy>(
        &mut self,
        triangles: &[[u16; 3]],
        runs: &[crate::mesh::Run<K>],
        paint: impl Fn(K) -> i32,
    ) {
        let mut from = 0;
        for run in runs {
            let paint = paint(run.kind);
            for triangle in triangles.get(from..run.end).unwrap_or_default() {
                let [Some(&a), Some(&b), Some(&c)] =
                    triangle.map(|corner| self.corners.get(usize::from(corner)))
                else {
                    continue;
                };
                self.samples.fill([a, b, c], paint);
            }
            from = run.end;
        }
    }

    /// A soft patch on the floor under what stands on it.
    fn shadow(&mut self, scene: &Scene, look: &Affine, projection: Projection) {
        const SIDES: usize = 40;
        const RINGS: [(f32, f32); 5] = [
            (0.25, 0.96),
            (0.5, 0.75),
            (0.75, 0.4),
            (0.9, 0.12),
            (1., 0.),
        ];
        let [x, z] = scene.shadow.center;
        let [half_x, half_z] = scene.shadow.half;
        let on_floor = |radius: f32, side: usize, light: f32| {
            let (sin, cos) = (side as f32 * std::f32::consts::TAU / SIDES as f32).sin_cos();
            let at = [x + half_x * radius * sin, 0., z + half_z * radius * cos];
            projection.corner(point(look, at), 1. + light * 253.)
        };
        let paint = Paint::Shadow as i32;
        let mut inner = (0., 1.);
        for outer in RINGS {
            for side in 0..SIDES {
                let a = on_floor(inner.0, side, inner.1);
                let b = on_floor(outer.0, side, outer.1);
                let c = on_floor(outer.0, side + 1, outer.1);
                let d = on_floor(inner.0, side + 1, inner.1);
                self.samples.fill([a, b, c], paint);
                self.samples.fill([a, c, d], paint);
            }
            inner = outer;
        }
    }

    /// Average the samples of every pixel in the drawn part of the view.
    fn resolve(&self, view: View) -> Picture {
        let drawn = |y: usize| {
            (y * GRID..(y + 1) * GRID)
                .map(|row| self.samples.row(row).1)
                .filter(|range| !range.is_empty())
                .reduce(|a, b| a.start.min(b.start)..a.end.max(b.end))
                .map(|range| range.start / GRID..range.end.div_ceil(GRID))
        };
        let mut bounds: Option<(usize, usize, std::ops::Range<usize>)> = None;
        for y in 0..view.height {
            if let Some(range) = drawn(y) {
                bounds = Some(match bounds {
                    None => (y, y + 1, range),
                    Some((top, _, all)) => (
                        top,
                        y + 1,
                        all.start.min(range.start)..all.end.max(range.end),
                    ),
                });
            }
        }
        let Some((top, bottom, across)) = bounds else {
            return Picture::default();
        };
        let (width, height) = (across.len(), bottom - top);
        let mut pixels = vec![0; width * height * 4];
        for (y, line) in (top..bottom).zip(pixels.chunks_exact_mut(width * 4)) {
            let Some(range) = drawn(y) else { continue };
            let samples = range.start * GRID..range.end * GRID;
            let rows: [&[i32]; GRID] = std::array::from_fn(|row| {
                self.samples
                    .row(y * GRID + row)
                    .0
                    .get(samples.clone())
                    .unwrap_or_default()
            });
            let offset = (range.start - across.start) * 4;
            let Some(colours) = self.colours.first_chunk::<COLOURS>() else {
                break;
            };
            for ((pixel, upper), lower) in line[offset..]
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(rows[0].as_chunks::<GRID>().0)
                .zip(rows[1].as_chunks::<GRID>().0)
            {
                *pixel = mean(colours, upper, lower);
            }
        }
        Picture {
            left: across.start,
            top,
            width,
            height,
            pixels,
        }
    }
}

/// The mean of a pixel's samples. Two channels are added at a time.
#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "by value the loop over the pixels takes half as long again"
)]
#[inline]
fn mean(colours: &[u32; COLOURS], upper: &[i32; GRID], lower: &[i32; GRID]) -> [u8; 4] {
    const EVEN: u32 = 0x00ff_00ff;
    const HALF: u32 = 0x0002_0002;
    let (mut even, mut odd) = (HALF, HALF);
    for &sample in upper.iter().chain(lower) {
        let colour = colours[colour_index(sample)];
        even += colour & EVEN;
        odd += (colour >> 8) & EVEN;
    }
    (((even >> 2) & EVEN) | (((odd >> 2) & EVEN) << 8)).to_le_bytes()
}

/// Pose, light and project every corner of `body`.
fn skin(body: &Body, bones: &[Affine], projection: Projection, corners: &mut Vec<Corner>) {
    corners.clear();
    corners.extend(body.vertices.iter().zip(&body.influences).map(
        |(&Vertex { position, normal }, influences)| {
            let bone = |index: u8| bones.get(usize::from(index)).copied().unwrap_or_default();
            let (first, share) = influences[0];
            let mixed = if share == u8::MAX {
                bone(first)
            } else {
                blend(*influences, bones)
            };
            projection.surface(point(&mixed, position), direction(&mixed, normal))
        },
    ));
}

/// The bones of a corner mixed by their shares.
#[inline]
fn blend(influences: [(u8, u8); 4], bones: &[Affine]) -> Affine {
    let mut total = [[0.; 4]; 3];
    for (index, share) in influences {
        let Some(bone) = bones.get(usize::from(index)).filter(|_| share > 0) else {
            break;
        };
        let share = f32::from(share) / 255.;
        for (row, bone) in total.iter_mut().zip(bone) {
            for (sum, part) in row.iter_mut().zip(bone) {
                *sum += part * share;
            }
        }
    }
    total
}
