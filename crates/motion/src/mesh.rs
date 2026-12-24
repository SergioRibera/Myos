//! What the packed files hold: bodies, equipment and clips.

use myos_core::muscle::Muscle;

use crate::math::{Affine, Quat, Vec3, affine, compose, lerp, nlerp};

/// What a stretch of a body's surface shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Surface {
    /// The muscle under it; `None` for head, hands, feet and joints.
    pub muscle: Option<Muscle>,
    /// Covered by the training clothes.
    pub fabric: bool,
}

/// What a stretch of a piece of equipment is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PropMaterial {
    /// Upholstery.
    Pad,
    /// The coloured details.
    Accent,
    /// Painted structure.
    Frame,
    /// Grips and feet.
    Rubber,
    /// Bare metal.
    Steel,
}

impl PropMaterial {
    /// Every material, by its number in the packed files.
    pub const ALL: [Self; 5] = [
        Self::Pad,
        Self::Accent,
        Self::Frame,
        Self::Rubber,
        Self::Steel,
    ];
}

/// Consecutive triangles that share a look, up to (not including) `end`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run<K> {
    /// Their look.
    pub kind: K,
    /// The index after the last triangle.
    pub end: usize,
}

/// A corner of the mesh, in metres at rest.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    /// Position.
    pub position: Vec3,
    /// Outward normal.
    pub normal: Vec3,
}

/// A bone. Parents come before their children.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Joint {
    /// The bone it hangs from.
    pub parent: Option<u8>,
    /// Rest rotation, relative to the parent.
    pub rotation: Quat,
    /// Rest position, relative to the parent.
    pub translation: Vec3,
    /// From the rest pose of the body to this bone.
    pub inverse_bind: Affine,
}

/// A skinned body.
#[derive(Debug, Clone, PartialEq)]
pub struct Body {
    /// The skeleton.
    pub joints: Vec<Joint>,
    /// The corners.
    pub vertices: Vec<Vertex>,
    /// Up to four bones per corner with their share of 255; unused ones
    /// have share zero and come last.
    pub influences: Vec<[(u8, u8); 4]>,
    /// Corner indices, outward faces counter-clockwise.
    pub triangles: Vec<[u16; 3]>,
    /// What the triangles show.
    pub runs: Vec<Run<Surface>>,
}

/// A piece of equipment.
#[derive(Debug, Clone, PartialEq)]
pub struct PropMesh {
    /// The corners.
    pub vertices: Vec<Vertex>,
    /// Corner indices, outward faces counter-clockwise.
    pub triangles: Vec<[u16; 3]>,
    /// What the triangles are made of.
    pub runs: Vec<Run<PropMaterial>>,
}

/// Positions over a clip: one per frame, or a single one that holds.
#[derive(Debug, Clone, PartialEq)]
pub struct TrackVec(pub Vec<Vec3>);

/// Rotations over a clip: one per frame, or a single one that holds.
#[derive(Debug, Clone, PartialEq)]
pub struct TrackQuat(pub Vec<Quat>);

/// The two frames around an instant and how far between them it is.
#[derive(Debug, Clone, Copy)]
struct Instant {
    frame: usize,
    part: f32,
}

impl TrackVec {
    fn at(&self, at: Instant) -> Vec3 {
        match (self.0.get(at.frame), self.0.get(at.frame + 1)) {
            (Some(&a), Some(&b)) => lerp(a, b, at.part),
            _ => self.0.last().copied().unwrap_or_default(),
        }
    }
}

impl TrackQuat {
    fn at(&self, at: Instant) -> Quat {
        match (self.0.get(at.frame), self.0.get(at.frame + 1)) {
            (Some(&a), Some(&b)) => nlerp(a, b, at.part),
            _ => self.0.last().copied().unwrap_or([0., 0., 0., 1.]),
        }
    }
}

/// How the camera takes a movement.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Framing {
    /// The point in the middle of the picture, metres.
    pub center: Vec3,
    /// What the picture has to hold around it, whichever way it is turned:
    /// half the width and half the height, metres.
    pub half: [f32; 2],
    /// The angle it is best seen from, degrees.
    pub yaw: f32,
    /// How far above the horizon the camera is, degrees.
    pub pitch: f32,
}

/// Where one piece of equipment is over a clip.
#[derive(Debug, Clone, PartialEq)]
pub struct PropTrack {
    /// Which mesh ([`crate::PropKind`] number).
    pub prop: u8,
    /// Its position.
    pub translation: TrackVec,
    /// Its rotation.
    pub rotation: TrackQuat,
}

impl PropTrack {
    /// Whether it never moves.
    #[must_use]
    pub const fn stands_still(&self) -> bool {
        self.translation.0.len() <= 1 && self.rotation.0.len() <= 1
    }
}

/// A movement: bone rotations shared by both bodies.
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    /// Frames a second.
    pub fps: u8,
    /// Frames, counting the last one, which repeats the first.
    pub frames: usize,
    /// How to look at it.
    pub framing: Framing,
    /// Where the hips are.
    pub hips: TrackVec,
    /// The rotation of every bone, in skeleton order.
    pub rotations: Vec<TrackQuat>,
    /// The equipment.
    pub props: Vec<PropTrack>,
}

/// The bone the clip moves through space.
const HIPS: usize = 0;

impl Clip {
    /// Seconds one repetition takes.
    #[must_use]
    pub fn duration(&self) -> f32 {
        self.frames.saturating_sub(1) as f32 / f32::from(self.fps.max(1))
    }

    fn instant(&self, seconds: f32) -> Instant {
        let last = self.frames.saturating_sub(1).max(1) as f32;
        let at = (seconds * f32::from(self.fps)).rem_euclid(last);
        Instant {
            frame: at as usize,
            part: at.fract(),
        }
    }

    /// Where every bone takes the rest pose of `body` at `seconds` (which
    /// wraps around), into `skin`.
    pub fn pose(&self, body: &Body, seconds: f32, skin: &mut Vec<Affine>) {
        let at = self.instant(seconds);
        skin.clear();
        for (index, joint) in body.joints.iter().enumerate() {
            let rotation = self
                .rotations
                .get(index)
                .map_or(joint.rotation, |track| track.at(at));
            let translation = if index == HIPS {
                self.hips.at(at)
            } else {
                joint.translation
            };
            let local = affine(rotation, translation);
            let world = joint
                .parent
                .and_then(|parent| skin.get(usize::from(parent)))
                .map_or(local, |parent| compose(parent, &local));
            skin.push(world);
        }
        for (world, joint) in skin.iter_mut().zip(&body.joints) {
            *world = compose(world, &joint.inverse_bind);
        }
    }

    /// Where the piece of equipment of `track` is at `seconds`.
    #[must_use]
    pub fn place(&self, track: &PropTrack, seconds: f32) -> Affine {
        let at = self.instant(seconds);
        affine(track.rotation.at(at), track.translation.at(at))
    }
}
