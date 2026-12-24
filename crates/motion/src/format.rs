//! The packed files, little endian: a tag, then counts followed by quantised
//! values. Positions are 16 bits inside the mesh's own box (0.03 mm on a
//! body), rotations four 16 bit parts, normals three 8 bit parts.

use std::fmt;

use myos_core::code::Code;
use myos_core::muscle::Muscle;

use crate::math::{Quat, Vec3, normalize};
use crate::mesh::{
    Body, Clip, Framing, Joint, PropMaterial, PropMesh, PropTrack, Run, Surface, TrackQuat,
    TrackVec, Vertex,
};

const BODY: [u8; 4] = *b"MYB1";
const PROP: [u8; 4] = *b"MYP1";
const CLIP: [u8; 4] = *b"MYC1";

/// The fabric bit of a surface, above every muscle code.
const FABRIC: u16 = 1 << 15;
/// The parent of the root bone.
const NO_PARENT: u8 = u8::MAX;

/// Why a packed file does not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FormatError {
    /// Another kind of file, or another version of the format.
    WrongTag {
        /// The tag of the file asked for.
        expected: [u8; 4],
    },
    /// It ends in the middle of a value.
    Truncated,
    /// There is more after the last value.
    TrailingBytes(usize),
    /// A surface names a muscle this build does not know.
    UnknownMuscle(u16),
    /// A surface is of a material this build does not know.
    UnknownMaterial(u16),
    /// A piece of equipment this build does not have.
    UnknownProp(u8),
    /// An index points outside of what it indexes.
    OutOfRange(&'static str),
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WrongTag { expected } => {
                write!(f, "not a {} file", String::from_utf8_lossy(expected))
            }
            Self::Truncated => f.write_str("the file ends early"),
            Self::TrailingBytes(count) => write!(f, "{count} bytes after the end"),
            Self::UnknownMuscle(code) => write!(f, "unknown muscle {code}"),
            Self::UnknownMaterial(code) => write!(f, "unknown material {code}"),
            Self::UnknownProp(code) => write!(f, "unknown equipment {code}"),
            Self::OutOfRange(what) => write!(f, "{what} out of range"),
        }
    }
}

impl std::error::Error for FormatError {}

/// Reads values off the front of a file.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn open(bytes: &'a [u8], expected: [u8; 4]) -> Result<Self, FormatError> {
        match bytes.split_first_chunk::<4>() {
            Some((tag, rest)) if *tag == expected => Ok(Self(rest)),
            _ => Err(FormatError::WrongTag { expected }),
        }
    }

    fn take<const N: usize>(&mut self) -> Result<[u8; N], FormatError> {
        let (head, rest) = self
            .0
            .split_first_chunk::<N>()
            .ok_or(FormatError::Truncated)?;
        self.0 = rest;
        Ok(*head)
    }

    fn u8(&mut self) -> Result<u8, FormatError> {
        self.take::<1>().map(|[byte]| byte)
    }

    fn u16(&mut self) -> Result<u16, FormatError> {
        self.take().map(u16::from_le_bytes)
    }

    fn f32(&mut self) -> Result<f32, FormatError> {
        self.take().map(f32::from_le_bytes)
    }

    fn array<T: Copy + Default, const N: usize>(
        &mut self,
        mut read: impl FnMut(&mut Self) -> Result<T, FormatError>,
    ) -> Result<[T; N], FormatError> {
        let mut values = [T::default(); N];
        for value in &mut values {
            *value = read(self)?;
        }
        Ok(values)
    }

    fn list<T>(
        &mut self,
        count: usize,
        mut read: impl FnMut(&mut Self) -> Result<T, FormatError>,
    ) -> Result<Vec<T>, FormatError> {
        (0..count).map(|_| read(self)).collect()
    }

    fn vertices(&mut self) -> Result<Vec<Vertex>, FormatError> {
        let count = usize::from(self.u16()?);
        let low: Vec3 = self.array(Self::f32)?;
        let size: Vec3 = self.array(Self::f32)?;
        self.list(count, |r| {
            let at: [u16; 3] = r.array(Self::u16)?;
            let normal: [u8; 3] = r.array(Self::u8)?;
            Ok(Vertex {
                position: std::array::from_fn(|i| {
                    low[i] + size[i] * f32::from(at[i]) / f32::from(u16::MAX)
                }),
                normal: normalize(normal.map(|part| f32::from(part as i8))),
            })
        })
    }

    fn triangles(&mut self, vertices: usize) -> Result<Vec<[u16; 3]>, FormatError> {
        let count = usize::from(self.u16()?);
        self.list(count, |r| {
            let corners: [u16; 3] = r.array(Self::u16)?;
            if corners
                .iter()
                .any(|&corner| usize::from(corner) >= vertices)
            {
                return Err(FormatError::OutOfRange("corner"));
            }
            Ok(corners)
        })
    }

    fn runs<K>(
        &mut self,
        triangles: usize,
        kind: impl Fn(u16) -> Result<K, FormatError>,
    ) -> Result<Vec<Run<K>>, FormatError> {
        let count = usize::from(self.u8()?);
        let runs = self.list(count, |r| {
            Ok(Run {
                kind: kind(r.u16()?)?,
                end: usize::from(r.u16()?),
            })
        })?;
        let ordered = runs.windows(2).all(|pair| pair[0].end <= pair[1].end);
        if !ordered || runs.last().map_or(0, |run| run.end) != triangles {
            return Err(FormatError::OutOfRange("run"));
        }
        Ok(runs)
    }

    fn quat(&mut self) -> Result<Quat, FormatError> {
        let parts: [u16; 4] = self.array(Self::u16)?;
        Ok(parts.map(|part| f32::from(part as i16) / f32::from(i16::MAX)))
    }

    /// A track is as long as the clip or a single value.
    fn track_len(&mut self, frames: usize) -> Result<usize, FormatError> {
        Ok(if self.u8()? == 0 { 1 } else { frames })
    }

    fn track_vec(&mut self, frames: usize) -> Result<TrackVec, FormatError> {
        let count = self.track_len(frames)?;
        self.list(count, |r| r.array(Self::f32)).map(TrackVec)
    }

    fn track_quat(&mut self, frames: usize) -> Result<TrackQuat, FormatError> {
        let count = self.track_len(frames)?;
        self.list(count, Self::quat).map(TrackQuat)
    }

    const fn finish(self) -> Result<(), FormatError> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(FormatError::TrailingBytes(self.0.len()))
        }
    }
}

/// Appends values to a file.
struct Writer(Vec<u8>);

impl Writer {
    fn u16(&mut self, value: u16) {
        self.0.extend(value.to_le_bytes());
    }

    /// A count; the packer keeps every list under 65 536.
    fn count(&mut self, count: usize) {
        self.u16(count.min(usize::from(u16::MAX)) as u16);
    }

    fn floats(&mut self, values: &[f32]) {
        for value in values {
            self.0.extend(value.to_le_bytes());
        }
    }

    fn vertices(&mut self, vertices: &[Vertex]) {
        let mut low = [f32::INFINITY; 3];
        let mut high = [f32::NEG_INFINITY; 3];
        for vertex in vertices {
            for i in 0..3 {
                low[i] = low[i].min(vertex.position[i]);
                high[i] = high[i].max(vertex.position[i]);
            }
        }
        let size: Vec3 = std::array::from_fn(|i| (high[i] - low[i]).max(f32::MIN_POSITIVE));
        self.count(vertices.len());
        self.floats(&low);
        self.floats(&size);
        for vertex in vertices {
            for i in 0..3 {
                let at = (vertex.position[i] - low[i]) / size[i];
                self.u16((at * f32::from(u16::MAX)).round() as u16);
            }
            for part in vertex.normal {
                self.0.push((part * 127.).round() as i8 as u8);
            }
        }
    }

    fn triangles(&mut self, triangles: &[[u16; 3]]) {
        self.count(triangles.len());
        for &corner in triangles.iter().flatten() {
            self.u16(corner);
        }
    }

    fn runs<K: Copy>(&mut self, runs: &[Run<K>], code: impl Fn(K) -> u16) {
        self.0.push(runs.len() as u8);
        for run in runs {
            self.u16(code(run.kind));
            self.count(run.end);
        }
    }

    fn quat(&mut self, value: Quat) {
        for part in value {
            self.u16((part * f32::from(i16::MAX)).round() as i16 as u16);
        }
    }

    fn track_vec(&mut self, track: &TrackVec) {
        self.0.push(u8::from(track.0.len() > 1));
        for value in &track.0 {
            self.floats(value);
        }
    }

    fn track_quat(&mut self, track: &TrackQuat) {
        self.0.push(u8::from(track.0.len() > 1));
        for &value in &track.0 {
            self.quat(value);
        }
    }
}

impl Surface {
    fn code(self) -> u16 {
        self.muscle.map_or(0, Code::code) | if self.fabric { FABRIC } else { 0 }
    }

    fn from_code(code: u16) -> Result<Self, FormatError> {
        let muscle = match code & !FABRIC {
            0 => None,
            muscle => Some(Muscle::from_code(muscle).ok_or(FormatError::UnknownMuscle(muscle))?),
        };
        Ok(Self {
            muscle,
            fabric: code & FABRIC != 0,
        })
    }
}

impl Body {
    /// Read a packed body.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, FormatError> {
        let mut r = Reader::open(bytes, BODY)?;
        let count = r.u8()?;
        let joints = (0..count)
            .map(|index| {
                let parent = match r.u8()? {
                    NO_PARENT => None,
                    parent if parent < index => Some(parent),
                    _ => return Err(FormatError::OutOfRange("parent bone")),
                };
                Ok(Joint {
                    parent,
                    rotation: r.array(Reader::f32)?,
                    translation: r.array(Reader::f32)?,
                    inverse_bind: r.array(|r| r.array(Reader::f32))?,
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let vertices = r.vertices()?;
        let influences = r.list(vertices.len(), |r| {
            let bones: [u8; 4] = r.array(Reader::u8)?;
            let shares: [u8; 4] = r.array(Reader::u8)?;
            if bones.iter().any(|&bone| bone >= count) {
                return Err(FormatError::OutOfRange("bone"));
            }
            Ok(std::array::from_fn(|i| (bones[i], shares[i])))
        })?;
        let triangles = r.triangles(vertices.len())?;
        let runs = r.runs(triangles.len(), Surface::from_code)?;
        r.finish()?;
        Ok(Self {
            joints,
            vertices,
            influences,
            triangles,
            runs,
        })
    }

    /// Pack it.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = Writer(BODY.to_vec());
        w.0.push(self.joints.len() as u8);
        for joint in &self.joints {
            w.0.push(joint.parent.unwrap_or(NO_PARENT));
            w.floats(&joint.rotation);
            w.floats(&joint.translation);
            w.floats(joint.inverse_bind.as_flattened());
        }
        w.vertices(&self.vertices);
        for influences in &self.influences {
            w.0.extend(influences.map(|(bone, _)| bone));
            w.0.extend(influences.map(|(_, share)| share));
        }
        w.triangles(&self.triangles);
        w.runs(&self.runs, Surface::code);
        w.0
    }
}

impl PropMesh {
    /// Read a packed piece of equipment.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, FormatError> {
        let mut r = Reader::open(bytes, PROP)?;
        let vertices = r.vertices()?;
        let triangles = r.triangles(vertices.len())?;
        let runs = r.runs(triangles.len(), |code| {
            PropMaterial::ALL
                .get(usize::from(code))
                .copied()
                .ok_or(FormatError::UnknownMaterial(code))
        })?;
        r.finish()?;
        Ok(Self {
            vertices,
            triangles,
            runs,
        })
    }

    /// Pack it.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = Writer(PROP.to_vec());
        w.vertices(&self.vertices);
        w.triangles(&self.triangles);
        w.runs(&self.runs, |material| material as u16);
        w.0
    }
}

impl Clip {
    /// Read a packed clip.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, FormatError> {
        let mut r = Reader::open(bytes, CLIP)?;
        let fps = r.u8()?;
        let frames = usize::from(r.u16()?);
        let framing = Framing {
            center: r.array(Reader::f32)?,
            half: r.array(Reader::f32)?,
            yaw: r.f32()?,
            pitch: r.f32()?,
        };
        let hips = r.track_vec(frames)?;
        let bones = usize::from(r.u8()?);
        let rotations = r.list(bones, |r| r.track_quat(frames))?;
        let props = usize::from(r.u8()?);
        let props = r.list(props, |r| {
            Ok(PropTrack {
                prop: r.u8()?,
                translation: r.track_vec(frames)?,
                rotation: r.track_quat(frames)?,
            })
        })?;
        r.finish()?;
        Ok(Self {
            fps,
            frames,
            framing,
            hips,
            rotations,
            props,
        })
    }

    /// Pack it.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = Writer(CLIP.to_vec());
        w.0.push(self.fps);
        w.count(self.frames);
        w.floats(&self.framing.center);
        w.floats(&self.framing.half);
        w.floats(&[self.framing.yaw, self.framing.pitch]);
        w.track_vec(&self.hips);
        w.0.push(self.rotations.len() as u8);
        for track in &self.rotations {
            w.track_quat(track);
        }
        w.0.push(self.props.len() as u8);
        for track in &self.props {
            w.0.push(track.prop);
            w.track_vec(&track.translation);
            w.track_quat(&track.rotation);
        }
        w.0
    }
}
