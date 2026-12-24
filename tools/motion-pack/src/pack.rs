//! From the sources to the packed files.

use std::collections::BTreeMap;
use std::path::Path;

use myos_core::muscle::Muscle;
use myos_motion::math::{Quat, Vec3, camera, direction, lerp, normalize, point};
use myos_motion::{
    Body, BodyShape, Clip, Framing, Joint, Movement, PropKind, PropMaterial, PropMesh, PropTrack,
    Run, Surface, TrackQuat, TrackVec, Vertex,
};

use crate::gltf::{Gltf, Node, PackError, Primitive, json};
use crate::outfit::{cover, crossing};
use crate::simplify::Surface as Mesh;

/// How far simplifying may move the surface of the equipment, metres.
const TOLERANCE: f64 = 0.0022;
/// Faces that meet at less than this look like one curved surface, degrees.
const CREASE: f32 = 42.;

fn unexpected(what: impl Into<String>) -> PackError {
    PackError::Unexpected(what.into())
}

/// Every packed file: name and contents.
pub(crate) fn all(sources: &Path) -> Result<Vec<(String, Vec<u8>)>, PackError> {
    let mut files = Vec::new();
    let mut bodies = Vec::new();
    let mut skeleton: Vec<String> = Vec::new();
    for (shape, name) in [(BodyShape::Female, "female"), (BodyShape::Male, "male")] {
        let gltf = Gltf::open(&sources.join(format!("models/character_{name}.glb")))?;
        let (body, names) = body(&gltf, shape)?;
        if !skeleton.is_empty() && skeleton != names {
            return Err(unexpected("the bodies have different skeletons"));
        }
        skeleton = names;
        files.push((format!("{name}.body"), body.to_bytes()));
        bodies.push(body);
    }
    let mut meshes = Vec::new();
    for kind in PropKind::ALL {
        let gltf = Gltf::open(&sources.join(format!("props/{}.glb", kind.slug())))?;
        let mesh = prop(&gltf)?;
        files.push((format!("{}.prop", kind.slug()), mesh.to_bytes()));
        meshes.push(mesh);
    }
    for movement in Movement::ALL {
        let slug = movement.slug();
        let gltf = Gltf::open(&sources.join(format!("animations/{slug}.glb")))?;
        let sheet = json(&sources.join(format!("animations/{slug}.json")))?;
        let mut clip = clip(&gltf, &sheet, &skeleton)?;
        frame(&mut clip, &bodies, &meshes);
        files.push((format!("{slug}.clip"), clip.to_bytes()));
    }
    Ok(files)
}

/// The muscle a material of the bodies stands for (`biceps_l`), `None` for
/// the rest of the body.
fn muscle(material: &str) -> Result<Option<Muscle>, PackError> {
    if material == "body" {
        return Ok(None);
    }
    let name = material
        .strip_suffix("_l")
        .or_else(|| material.strip_suffix("_r"))
        .unwrap_or(material);
    Muscle::ALL
        .into_iter()
        .find(|muscle| {
            // `UpperBack` is `upper_back` in the sources.
            let mut snake = String::new();
            for letter in format!("{muscle:?}").chars() {
                if letter.is_uppercase() && !snake.is_empty() {
                    snake.push('_');
                }
                snake.extend(letter.to_lowercase());
            }
            snake == name
        })
        .map(Some)
        .ok_or_else(|| unexpected(format!("no muscle for the material {material}")))
}

/// The bones with parents first.
struct Skeleton {
    joints: Vec<Joint>,
    names: Vec<String>,
    /// The new index of every bone of the source.
    places: Vec<u8>,
}

fn skeleton(gltf: &Gltf) -> Result<Skeleton, PackError> {
    let nodes = gltf.nodes();
    let bones = gltf.skin()?;
    let depth = |mut node: usize| {
        let mut depth = 0;
        while let Some(parent) = nodes[node].parent {
            depth += 1;
            node = parent;
        }
        depth
    };
    let mut order: Vec<usize> = (0..bones.len()).collect();
    order.sort_by_key(|&bone| (depth(bones[bone].0), nodes[bones[bone].0].name.clone()));
    let place = |node: usize| order.iter().position(|&bone| bones[bone].0 == node);
    let joints: Vec<Joint> = order
        .iter()
        .map(|&bone| {
            let (node, inverse_bind) = bones[bone];
            let Node {
                parent,
                translation,
                rotation,
                ..
            } = nodes[node];
            Joint {
                parent: parent.and_then(place).map(|parent| parent as u8),
                rotation,
                translation,
                inverse_bind,
            }
        })
        .collect();
    let names: Vec<String> = order
        .iter()
        .map(|&bone| nodes[bones[bone].0].name.clone())
        .collect();
    if names.first().map(String::as_str) != Some("hips")
        || joints.iter().skip(1).any(|joint| joint.parent.is_none())
    {
        return Err(unexpected("the hips are not the root of the skeleton"));
    }
    let mut places = vec![0; bones.len()];
    for (new, &old) in order.iter().enumerate() {
        places[old] = new as u8;
    }
    Ok(Skeleton {
        joints,
        names,
        places,
    })
}

type Influences = [(u8, u8); 4];

/// The four shares as parts of 255, largest first, in new bone order.
fn influences((bones, weights): ([u8; 4], [f32; 4]), places: &[u8]) -> Influences {
    let total: f32 = weights.iter().sum();
    let mut shares: Influences = std::array::from_fn(|i| {
        (
            places[usize::from(bones[i])],
            (weights[i] / total * 255.).round() as u8,
        )
    });
    shares.sort_by_key(|&(bone, share)| (std::cmp::Reverse(share), bone));
    let rest: u16 = shares[1..].iter().map(|&(_, share)| u16::from(share)).sum();
    shares[0].1 = (255 - rest) as u8;
    shares.map(|(bone, share)| if share == 0 { (0, 0) } else { (bone, share) })
}

/// The influences of a corner cut between `a` and `b` at `t`.
fn mix(a: Influences, b: Influences, t: f32) -> Influences {
    let mut sums: BTreeMap<u8, f32> = BTreeMap::new();
    for (list, part) in [(a, 1. - t), (b, t)] {
        for (bone, share) in list {
            *sums.entry(bone).or_default() += f32::from(share) * part;
        }
    }
    let mut largest: Vec<(u8, f32)> = sums.into_iter().collect();
    largest.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    largest.resize(4, (0, 0.));
    let identity: Vec<u8> = (0..=u8::MAX).collect();
    influences(
        (
            std::array::from_fn(|i| largest[i].0),
            std::array::from_fn(|i| largest[i].1),
        ),
        &identity,
    )
}

/// Corners being gathered, each one kept once.
#[derive(Default)]
struct Corners {
    list: Vec<(Vertex, Influences)>,
    seen: BTreeMap<[u32; 6], usize>,
}

impl Corners {
    fn add(&mut self, vertex: Vertex, influences: Influences) -> usize {
        let [x, y, z] = vertex.position.map(f32::to_bits);
        let [u, v, w] = vertex.normal.map(f32::to_bits);
        *self.seen.entry([x, y, z, u, v, w]).or_insert_with(|| {
            self.list.push((vertex, influences));
            self.list.len() - 1
        })
    }

    /// The corner where the edge of the clothes crosses the side `a`-`b`.
    /// The lower index goes first, so both triangles of a side agree.
    fn cut(&mut self, shape: BodyShape, a: usize, b: usize) -> usize {
        let ((va, ia), (vb, ib)) = (self.list[a.min(b)], self.list[a.max(b)]);
        let t = crossing(shape, &va, &vb);
        self.add(
            Vertex {
                position: lerp(va.position, vb.position, t),
                normal: normalize(lerp(va.normal, vb.normal, t)),
            },
            mix(ia, ib, t),
        )
    }
}

fn body(gltf: &Gltf, shape: BodyShape) -> Result<(Body, Vec<String>), PackError> {
    let Skeleton {
        joints,
        names,
        places,
    } = skeleton(gltf)?;
    let mut corners = Corners::default();
    let mut surfaces: BTreeMap<(usize, bool), Vec<[usize; 3]>> = BTreeMap::new();
    for part in gltf.primitives()? {
        let muscle = muscle(&part.material)?;
        let order = muscle.map_or(0, |muscle| muscle.index() + 1);
        let indices: Vec<usize> = part
            .positions
            .iter()
            .zip(&part.normals)
            .zip(&part.influences)
            .map(|((&position, &normal), &weights)| {
                corners.add(Vertex { position, normal }, influences(weights, &places))
            })
            .collect();
        for triangle in &part.triangles {
            let triangle = triangle.map(|corner| indices[corner]);
            for (piece, fabric) in dress(&mut corners, shape, triangle) {
                surfaces.entry((order, fabric)).or_default().push(piece);
            }
        }
    }
    let mut triangles = Vec::new();
    let mut runs = Vec::new();
    for ((order, fabric), list) in surfaces {
        triangles.extend(list);
        runs.push(Run {
            kind: Surface {
                muscle: order.checked_sub(1).map(|index| Muscle::ALL[index]),
                fabric,
            },
            end: triangles.len(),
        });
    }
    let (vertices, influences) = corners.list.into_iter().unzip();
    Ok((
        Body {
            joints,
            vertices,
            influences,
            triangles: narrow(&triangles)?,
            runs,
        },
        names,
    ))
}

/// Split a triangle along the edge of the clothes.
fn dress(corners: &mut Corners, shape: BodyShape, triangle: [usize; 3]) -> Vec<([usize; 3], bool)> {
    let covered = triangle.map(|corner| cover(shape, corners.list[corner].0.position) > 0.);
    // Turn it so that the corner that is alone on its side comes first.
    let alone =
        (0..3).find(|&i| covered[i] != covered[(i + 1) % 3] && covered[i] != covered[(i + 2) % 3]);
    let Some(first) = alone else {
        return vec![(triangle, covered[0])];
    };
    let [a, b, c] = std::array::from_fn(|i| triangle[(first + i) % 3]);
    let (ab, ac) = (corners.cut(shape, a, b), corners.cut(shape, a, c));
    let side = covered[first];
    vec![
        ([a, ab, ac], side),
        ([ab, b, c], !side),
        ([ab, c, ac], !side),
    ]
}

fn narrow(triangles: &[[usize; 3]]) -> Result<Vec<[u16; 3]>, PackError> {
    triangles
        .iter()
        .map(|corners| {
            let mut narrow = [0; 3];
            for (narrow, &corner) in narrow.iter_mut().zip(corners) {
                *narrow = u16::try_from(corner).map_err(|_| unexpected("too many corners"))?;
            }
            Ok(narrow)
        })
        .collect()
}

/// `Steel` is `steel` in the sources.
fn material_name(material: PropMaterial) -> String {
    format!("{material:?}").to_lowercase()
}

fn prop(gltf: &Gltf) -> Result<PropMesh, PackError> {
    let mut mesh = PropMesh {
        vertices: Vec::new(),
        triangles: Vec::new(),
        runs: Vec::new(),
    };
    let primitives = gltf.primitives()?;
    for material in PropMaterial::ALL {
        let name = material_name(material);
        for Primitive {
            positions,
            triangles,
            ..
        } in primitives.iter().filter(|part| part.material == name)
        {
            let mut surface = Mesh::weld(positions, triangles);
            surface.simplify(TOLERANCE);
            let (corners, triangles) = surface.shaded(CREASE);
            let first = mesh.vertices.len();
            mesh.vertices.extend(
                corners
                    .iter()
                    .map(|&(position, normal)| Vertex { position, normal }),
            );
            mesh.triangles.extend(narrow(
                &triangles
                    .iter()
                    .map(|t| t.map(|c| c + first))
                    .collect::<Vec<_>>(),
            )?);
        }
        mesh.runs.push(Run {
            kind: material,
            end: mesh.triangles.len(),
        });
    }
    if primitives.iter().any(|part| {
        !PropMaterial::ALL
            .iter()
            .any(|m| material_name(*m) == part.material)
    }) {
        return Err(unexpected("a piece of equipment has an unknown material"));
    }
    Ok(mesh)
}

/// The keys of a track, one per frame; one alone when they never change.
fn keys<const N: usize>(
    gltf: &Gltf,
    node: &Node,
    path: &str,
    rest: [f32; N],
    frames: usize,
) -> Result<Vec<[f32; N]>, PackError> {
    let Some((times, values)) = gltf.track::<N>(&node.name, path)? else {
        return Ok(vec![rest]);
    };
    let still = values.iter().all(|value| {
        value
            .iter()
            .zip(values[0])
            .all(|(a, b)| (a - b).abs() < 1e-6)
    });
    if still {
        return Ok(vec![values[0]]);
    }
    if times.len() != frames {
        return Err(unexpected(format!(
            "{} {path} has {} keys instead of {frames}",
            node.name,
            times.len()
        )));
    }
    Ok(values)
}

fn clip(gltf: &Gltf, sheet: &serde_json::Value, skeleton: &[String]) -> Result<Clip, PackError> {
    let number = |value: &serde_json::Value, what: &str| {
        value
            .as_f64()
            .ok_or_else(|| unexpected(format!("the sheet has no {what}")))
    };
    let fps = number(&sheet["fps"], "fps")?;
    let duration = number(&sheet["duration_s"], "duration")?;
    let frames = (duration * fps).round() as usize + 1;
    let nodes = gltf.nodes();
    let find = |name: &str| {
        nodes
            .iter()
            .find(|node| node.name == name)
            .ok_or_else(|| unexpected(format!("the clip has no {name}")))
    };
    let turn = |node: &Node| -> Result<TrackQuat, PackError> {
        let keys: Vec<Quat> = keys(gltf, node, "rotation", node.rotation, frames)?;
        Ok(TrackQuat(keys))
    };
    let slide = |node: &Node| -> Result<TrackVec, PackError> {
        let keys: Vec<Vec3> = keys(gltf, node, "translation", node.translation, frames)?;
        Ok(TrackVec(keys))
    };
    let mut props = Vec::new();
    for prop in sheet["props"].as_array().into_iter().flatten() {
        let slug = prop["prop"].as_str().unwrap_or_default();
        let number = PropKind::ALL
            .iter()
            .position(|kind| kind.slug() == slug)
            .ok_or_else(|| unexpected(format!("no equipment {slug}")))?;
        let node = find(prop["node"].as_str().unwrap_or_default())?;
        props.push(PropTrack {
            prop: number as u8,
            translation: slide(node)?,
            rotation: turn(node)?,
        });
    }
    let camera = &sheet["camera"];
    Ok(Clip {
        fps: fps as u8,
        frames,
        framing: Framing {
            center: [0.; 3],
            half: [1.; 2],
            yaw: number(&camera["yaw_deg"], "yaw")? as f32,
            pitch: number(&camera["pitch_deg"], "pitch")? as f32,
        },
        hips: slide(find("hips")?)?,
        rotations: skeleton
            .iter()
            .map(|name| turn(find(name)?))
            .collect::<Result<_, _>>()?,
        props,
    })
}

/// Centre the camera on everything the clip moves through, wide enough for
/// both bodies from every side.
fn frame(clip: &mut Clip, bodies: &[Body], props: &[PropMesh]) {
    /// Every this many frames is enough to find the extremes.
    const EVERY: usize = 5;
    const TURNS: usize = 24;
    let mut cloud: Vec<Vec3> = Vec::new();
    let mut bones = Vec::new();
    for frame in (0..clip.frames).step_by(EVERY) {
        let seconds = frame as f32 / f32::from(clip.fps);
        for body in bodies {
            clip.pose(body, seconds, &mut bones);
            for (vertex, influences) in body.vertices.iter().zip(&body.influences) {
                cloud.push(point(&bones[usize::from(influences[0].0)], vertex.position));
            }
        }
        for track in &clip.props {
            let place = clip.place(track, seconds);
            let mesh = &props[usize::from(track.prop)];
            cloud.extend(
                mesh.vertices
                    .iter()
                    .map(|vertex| point(&place, vertex.position)),
            );
        }
    }
    let mut low = [f32::INFINITY; 3];
    let mut high = [f32::NEG_INFINITY; 3];
    for p in &cloud {
        for i in 0..3 {
            low[i] = low[i].min(p[i]);
            high[i] = high[i].max(p[i]);
        }
    }
    // Whole centimetres: the last bits of a sine differ between machines.
    let round = |value: f32| (value * 100.).round() / 100.;
    let center: Vec3 = std::array::from_fn(|i| round(f32::midpoint(low[i], high[i])));
    let mut half = [0_f32; 2];
    for turn in 0..TURNS {
        let yaw = turn as f32 * std::f32::consts::TAU / TURNS as f32;
        let look = camera(yaw, clip.framing.pitch.to_radians());
        for p in &cloud {
            let seen = direction(&look, std::array::from_fn(|i| p[i] - center[i]));
            half = [half[0].max(seen[0].abs()), half[1].max(seen[1].abs())];
        }
    }
    clip.framing.center = center;
    clip.framing.half = half.map(|half| (half * 100. + 3.).ceil() / 100.);
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]
mod tests {
    use myos_motion::math::{IDENTITY, affine, compose};

    use super::*;

    #[test]
    fn at_rest_no_bone_moves_the_body() {
        for shape in [BodyShape::Female, BodyShape::Male] {
            let body = shape.body().unwrap();
            let mut worlds = Vec::new();
            for joint in &body.joints {
                let local = affine(joint.rotation, joint.translation);
                let world = joint.parent.map_or(local, |parent| {
                    compose(&worlds[usize::from(parent)], &local)
                });
                worlds.push(world);
                let skin = compose(&world, &joint.inverse_bind);
                for (row, still) in skin.iter().zip(IDENTITY) {
                    for (part, still) in row.iter().zip(still) {
                        assert!((part - still).abs() < 1e-4, "{shape:?}: {skin:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn influences_add_up_and_keep_the_largest_first() {
        let places: Vec<u8> = (0..=u8::MAX).collect();
        let list = influences(([4, 9, 2, 0], [0.2, 0.5, 0.3, 0.]), &places);
        assert_eq!(list.map(|(bone, _)| bone), [9, 2, 4, 0]);
        assert_eq!(
            list.iter().map(|&(_, share)| u16::from(share)).sum::<u16>(),
            255
        );
        let cut = mix(list, [(7, 255), (0, 0), (0, 0), (0, 0)], 0.5);
        assert_eq!(cut[0].0, 7);
        assert_eq!(
            cut.iter().map(|&(_, share)| u16::from(share)).sum::<u16>(),
            255
        );
    }

    #[test]
    fn the_clothes_split_a_triangle_without_losing_area() {
        let at = |x: f32, y: f32| Vertex {
            position: [x, y, 0.1],
            normal: [0., 0., 1.],
        };
        let mut corners = Corners::default();
        let one = [(0, 255), (0, 0), (0, 0), (0, 0)];
        let triangle = [at(0., 0.98), at(0.05, 1.06), at(-0.05, 1.06)].map(|v| corners.add(v, one));
        let pieces = dress(&mut corners, BodyShape::Male, triangle);
        assert_eq!(pieces.iter().filter(|(_, fabric)| *fabric).count(), 1);
        assert_eq!(pieces.len(), 3);
        let area = |t: [usize; 3]| {
            let [a, b, c] = t.map(|corner| corners.list[corner].0.position);
            (b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])
        };
        let sum: f32 = pieces.iter().map(|&(piece, _)| area(piece)).sum();
        assert!((sum - area(triangle)).abs() < 1e-6);
        assert!(pieces.iter().all(|&(piece, _)| area(piece) > 0.));
    }
}
