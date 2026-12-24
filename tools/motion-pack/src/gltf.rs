//! The part of binary glTF the sources use: one buffer, triangle lists,
//! translation / rotation tracks.

use std::fmt;
use std::path::{Path, PathBuf};

use myos_motion::math::{Affine, Quat, Vec3};
use serde_json::Value;

/// Why the sources cannot be packed.
#[derive(Debug)]
pub(crate) enum PackError {
    /// A file does not read.
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    /// A file is not JSON or not binary glTF.
    Malformed { path: PathBuf, reason: String },
    /// The sources do not have the shape the app's format needs.
    Unexpected(String),
}

impl fmt::Display for PackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Malformed { path, reason } => write!(f, "{}: {reason}", path.display()),
            Self::Unexpected(what) => f.write_str(what),
        }
    }
}

impl std::error::Error for PackError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Malformed { .. } | Self::Unexpected(_) => None,
        }
    }
}

/// A file's bytes.
pub(crate) fn read(path: &Path) -> Result<Vec<u8>, PackError> {
    std::fs::read(path).map_err(|source| PackError::Io {
        path: path.to_owned(),
        source,
    })
}

/// A file's JSON.
pub(crate) fn json(path: &Path) -> Result<Value, PackError> {
    serde_json::from_slice(&read(path)?).map_err(|error| PackError::Malformed {
        path: path.to_owned(),
        reason: error.to_string(),
    })
}

/// A list of `N` numbers; missing ones keep `default`.
fn numbers<const N: usize>(value: &Value, default: [f32; N]) -> [f32; N] {
    std::array::from_fn(|i| value[i].as_f64().map_or(default[i], |number| number as f32))
}

/// The times of a track and its values.
pub(crate) type Keys<const N: usize> = (Vec<f32>, Vec<[f32; N]>);

/// A binary glTF file.
#[derive(Debug)]
pub(crate) struct Gltf {
    path: PathBuf,
    root: Value,
    data: Vec<u8>,
}

/// Triangles of one material.
#[derive(Debug)]
pub(crate) struct Primitive {
    pub(crate) material: String,
    pub(crate) positions: Vec<Vec3>,
    pub(crate) normals: Vec<Vec3>,
    /// Bones and weights, on skinned meshes.
    pub(crate) influences: Vec<([u8; 4], [f32; 4])>,
    pub(crate) triangles: Vec<[usize; 3]>,
}

/// A node's own transform and place in the tree.
#[derive(Debug, Clone)]
pub(crate) struct Node {
    pub(crate) name: String,
    pub(crate) parent: Option<usize>,
    pub(crate) translation: Vec3,
    pub(crate) rotation: Quat,
}

impl Gltf {
    /// Read a GLB file.
    pub(crate) fn open(path: &Path) -> Result<Self, PackError> {
        let malformed = |reason: &str| PackError::Malformed {
            path: path.to_owned(),
            reason: reason.to_owned(),
        };
        let bytes = read(path)?;
        let length = bytes
            .get(12..16)
            .and_then(|length| length.try_into().ok())
            .map(u32::from_le_bytes)
            .ok_or_else(|| malformed("no header"))? as usize;
        let text = bytes
            .get(20..20 + length)
            .ok_or_else(|| malformed("no JSON chunk"))?;
        let root = serde_json::from_slice(text).map_err(|error| malformed(&error.to_string()))?;
        Ok(Self {
            path: path.to_owned(),
            root,
            data: bytes.get(28 + length..).unwrap_or_default().to_vec(),
        })
    }

    fn malformed(&self, reason: impl Into<String>) -> PackError {
        PackError::Malformed {
            path: self.path.clone(),
            reason: reason.into(),
        }
    }

    /// The values of an accessor, `N` components each, as numbers.
    fn accessor<const N: usize>(&self, index: &Value) -> Result<Vec<[f32; N]>, PackError> {
        let field = |value: &Value, name: &str| value[name].as_u64().unwrap_or(0) as usize;
        let accessor = index
            .as_u64()
            .map(|index| &self.root["accessors"][index as usize])
            .ok_or_else(|| self.malformed("an accessor is missing"))?;
        let view = &self.root["bufferViews"][field(accessor, "bufferView")];
        let size = match field(accessor, "componentType") {
            5121 => 1,
            5123 => 2,
            5125 | 5126 => 4,
            other => return Err(self.malformed(format!("component type {other}"))),
        };
        let float = field(accessor, "componentType") == 5126;
        let stride = match field(view, "byteStride") {
            0 => size * N,
            stride => stride,
        };
        let start = field(view, "byteOffset") + field(accessor, "byteOffset");
        (0..field(accessor, "count"))
            .map(|item| {
                let mut values = [0.; N];
                for (part, value) in values.iter_mut().enumerate() {
                    let at = start + item * stride + part * size;
                    let bytes = self
                        .data
                        .get(at..at + size)
                        .ok_or_else(|| self.malformed("an accessor leaves the buffer"))?;
                    let mut word = [0; 4];
                    word[..size].copy_from_slice(bytes);
                    *value = if float {
                        f32::from_le_bytes(word)
                    } else {
                        u32::from_le_bytes(word) as f32
                    };
                }
                Ok(values)
            })
            .collect()
    }

    /// The meshes, by material.
    pub(crate) fn primitives(&self) -> Result<Vec<Primitive>, PackError> {
        let list = self.root["meshes"][0]["primitives"]
            .as_array()
            .ok_or_else(|| self.malformed("no mesh"))?;
        list.iter()
            .map(|primitive| {
                let attributes = &primitive["attributes"];
                let material = primitive["material"].as_u64().unwrap_or(0) as usize;
                let influences = if attributes["JOINTS_0"].is_null() {
                    Vec::new()
                } else {
                    let bones = self.accessor::<4>(&attributes["JOINTS_0"])?;
                    let weights = self.accessor::<4>(&attributes["WEIGHTS_0"])?;
                    bones
                        .into_iter()
                        .map(|bones| bones.map(|bone| bone as u8))
                        .zip(weights)
                        .collect()
                };
                let indices = self.accessor::<1>(&primitive["indices"])?;
                Ok(Primitive {
                    material: self.root["materials"][material]["name"]
                        .as_str()
                        .unwrap_or_default()
                        .to_owned(),
                    positions: self.accessor(&attributes["POSITION"])?,
                    normals: self.accessor(&attributes["NORMAL"])?,
                    influences,
                    triangles: indices
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .map(|corners| std::array::from_fn(|i| corners[i][0] as usize))
                        .collect(),
                })
            })
            .collect()
    }

    /// Every node, by index.
    pub(crate) fn nodes(&self) -> Vec<Node> {
        let list = self.root["nodes"].as_array().map_or(&[][..], Vec::as_slice);
        let mut nodes: Vec<Node> = list
            .iter()
            .map(|node| Node {
                name: node["name"].as_str().unwrap_or_default().to_owned(),
                parent: None,
                translation: numbers(&node["translation"], [0.; 3]),
                rotation: numbers(&node["rotation"], [0., 0., 0., 1.]),
            })
            .collect();
        for (parent, node) in list.iter().enumerate() {
            for child in node["children"].as_array().into_iter().flatten() {
                if let Some(child) = child
                    .as_u64()
                    .and_then(|child| nodes.get_mut(child as usize))
                {
                    child.parent = Some(parent);
                }
            }
        }
        nodes
    }

    /// The bones of the skin: node index and inverse bind matrix.
    pub(crate) fn skin(&self) -> Result<Vec<(usize, Affine)>, PackError> {
        let skin = &self.root["skins"][0];
        let matrices = self.accessor::<16>(&skin["inverseBindMatrices"])?;
        let joints = skin["joints"]
            .as_array()
            .ok_or_else(|| self.malformed("no skin"))?;
        Ok(joints
            .iter()
            .map(|joint| joint.as_u64().unwrap_or(0) as usize)
            .zip(matrices.iter().map(|columns| {
                std::array::from_fn(|row| std::array::from_fn(|column| columns[column * 4 + row]))
            }))
            .collect())
    }

    /// The keys of `path` (`rotation` or `translation`) on the node `name`:
    /// times and values.
    pub(crate) fn track<const N: usize>(
        &self,
        name: &str,
        path: &str,
    ) -> Result<Option<Keys<N>>, PackError> {
        let animation = &self.root["animations"][0];
        for channel in animation["channels"].as_array().into_iter().flatten() {
            let target = &channel["target"];
            let node = target["node"].as_u64().unwrap_or(u64::MAX) as usize;
            if self.root["nodes"][node]["name"] == name && target["path"] == path {
                let sampler =
                    &animation["samplers"][channel["sampler"].as_u64().unwrap_or(0) as usize];
                let times = self.accessor::<1>(&sampler["input"])?;
                let values = self.accessor(&sampler["output"])?;
                return Ok(Some((
                    times.into_iter().map(|[time]| time).collect(),
                    values,
                )));
            }
        }
        Ok(None)
    }
}
