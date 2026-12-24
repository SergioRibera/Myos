//! The shipped movements, read and drawn with both bodies.

#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

use myos_core::exercise::ExerciseId;
use myos_core::muscle::Muscle;
use myos_core::starter::catalog_exercise_id;
use myos_motion::math::{Vec3, point, sub};
use myos_motion::{
    Body, BodyShape, Clip, FormatError, Movement, Paints, Picture, PropKind, PropMesh, Renderer,
    Scene, View,
};

const SHAPES: [BodyShape; 2] = [BodyShape::Female, BodyShape::Male];
const PRIMARY: [u8; 3] = [255, 0, 0];
const SECONDARY: [u8; 3] = [0, 0, 255];

fn paints(primary: &[Muscle], secondary: &[Muscle]) -> Paints {
    Paints {
        skin: [200; 3],
        fabric: [60; 3],
        primary: PRIMARY,
        secondary: SECONDARY,
        equipment: [[90; 3]; 5],
        shadow: ([0; 3], 0),
        primary_muscles: primary.to_vec(),
        secondary_muscles: secondary.to_vec(),
    }
}

fn view(scene: &Scene, yaw: f32) -> View {
    View {
        yaw,
        pitch: scene.clip.framing.pitch,
        width: 240,
        height: 200,
    }
}

fn scenes() -> impl Iterator<Item = (Movement, BodyShape, Scene)> {
    Movement::ALL.into_iter().flat_map(|movement| {
        SHAPES.map(|shape| (movement, shape, Scene::load(movement, shape).unwrap()))
    })
}

/// Pixels much redder and much bluer than their other channels.
fn painted(picture: &Picture) -> (usize, usize) {
    let count = |main: usize, others: [usize; 2]| {
        picture
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| {
                others.map(|other| u16::from(pixel[other]) + 60) < [u16::from(pixel[main]); 2]
            })
            .count()
    };
    (count(0, [1, 2]), count(2, [0, 1]))
}

/// The posed corners of a body.
fn posed(scene: &Scene, seconds: f32) -> Vec<Vec3> {
    let mut bones = Vec::new();
    scene.clip.pose(&scene.body, seconds, &mut bones);
    scene
        .body
        .vertices
        .iter()
        .zip(&scene.body.influences)
        .map(|(vertex, influences)| {
            let mut at = [0.; 3];
            for &(bone, share) in influences {
                let moved = point(&bones[usize::from(bone)], vertex.position);
                for (at, moved) in at.iter_mut().zip(moved) {
                    *at += moved * f32::from(share) / 255.;
                }
            }
            at
        })
        .collect()
}

fn distance(a: Vec3, b: Vec3) -> f32 {
    sub(a, b).iter().map(|part| part * part).sum::<f32>().sqrt()
}

#[test]
fn every_movement_reads_with_both_bodies() {
    for (movement, _, scene) in scenes() {
        assert_eq!(scene.body.joints.len(), 31);
        assert_eq!(scene.clip.rotations.len(), 31);
        assert!(scene.body.triangles.len() >= 18_036);
        for muscle in Muscle::ALL {
            assert!(
                scene
                    .body
                    .runs
                    .iter()
                    .any(|run| run.kind.muscle == Some(muscle)),
                "{muscle:?}"
            );
        }
        let (seconds, props) = match movement {
            Movement::BodyweightSquat => (4.2, 0),
            Movement::SeatedCableRow => (5., 2),
            Movement::DumbbellBenchPress => (4.8, 3),
        };
        assert!((scene.clip.duration() - seconds).abs() < 1e-4);
        assert_eq!(scene.props.len(), props);
    }
}

#[test]
fn only_the_catalog_exercises_with_a_movement_have_one() {
    for movement in Movement::ALL {
        let id = catalog_exercise_id(movement.slug());
        assert_eq!(Movement::of(id), Some(movement));
    }
    assert_eq!(Movement::of(catalog_exercise_id("barbell-squat")), None);
    assert_eq!(Movement::of(ExerciseId::from(uuid::Uuid::nil())), None);
}

#[test]
fn the_end_meets_the_beginning() {
    for (movement, shape, scene) in scenes() {
        let step = 1. / f32::from(scene.clip.fps);
        let (first, next) = (posed(&scene, 0.), posed(&scene, step));
        let last = posed(&scene, scene.clip.duration() - 1e-4);
        let gap = |a: &[Vec3], b: &[Vec3]| {
            a.iter()
                .zip(b)
                .map(|(&a, &b)| distance(a, b))
                .fold(0., f32::max)
        };
        assert!(gap(&first, &last) < 1e-3, "{movement:?} {shape:?} jumps");
        assert!(
            gap(&first, &next) < 0.05,
            "{movement:?} {shape:?} starts too fast"
        );
        for track in &scene.clip.props {
            let (a, b) = (
                scene.clip.place(track, 0.),
                scene.clip.place(track, scene.clip.duration() - 1e-4),
            );
            assert!(distance(point(&a, [0.1; 3]), point(&b, [0.1; 3])) < 1e-3);
        }
    }
}

#[test]
fn feet_stay_on_the_floor_and_hands_on_what_they_hold() {
    for (movement, shape, scene) in scenes() {
        let frames = scene.clip.frames;
        for frame in (0..frames).step_by(9) {
            let seconds = frame as f32 / f32::from(scene.clip.fps);
            let body = posed(&scene, seconds);
            let lowest = body.iter().map(|p| p[1]).fold(f32::INFINITY, f32::min);
            if movement != Movement::SeatedCableRow {
                assert!(lowest.abs() < 0.02, "{movement:?} {shape:?}: {lowest} m");
            }
            for (track, mesh) in scene.clip.props.iter().zip(&scene.props) {
                let kind = PropKind::ALL[usize::from(track.prop)];
                if !matches!(kind, PropKind::Dumbbell | PropKind::VHandle) {
                    continue;
                }
                let place = scene.clip.place(track, seconds);
                let near = mesh
                    .vertices
                    .iter()
                    .step_by(7)
                    .flat_map(|vertex| {
                        let at = point(&place, vertex.position);
                        body.iter().map(move |&p| distance(p, at))
                    })
                    .fold(f32::INFINITY, f32::min);
                assert!(near < 0.015, "{movement:?} {shape:?} lets go: {near} m");
            }
        }
    }
}

#[test]
fn working_muscles_and_nothing_else_take_their_colour() {
    let mut renderer = Renderer::default();
    let cases = [
        (
            Movement::BodyweightSquat,
            Muscle::Quadriceps,
            Muscle::Glutes,
            90.,
        ),
        (
            Movement::SeatedCableRow,
            Muscle::UpperBack,
            Muscle::Biceps,
            64.,
        ),
        (
            Movement::DumbbellBenchPress,
            Muscle::Chest,
            Muscle::Triceps,
            39.,
        ),
    ];
    for (movement, primary, secondary, yaw) in cases {
        for shape in SHAPES {
            let scene = Scene::load(movement, shape).unwrap();
            let view = view(&scene, yaw);
            let mut painted = |paints: &Paints| painted(&renderer.draw(&scene, 0., view, paints).0);
            assert_eq!(painted(&paints(&[], &[])), (0, 0));
            let (red, blue) = painted(&paints(&[primary], &[secondary]));
            assert!(red > 60, "{movement:?} {shape:?}: {red}");
            assert!(blue > 20, "{movement:?} {shape:?}: {blue}");
            // A muscle in both lists does the work.
            let (both, none) = painted(&paints(&[primary], &[primary]));
            assert!(both >= red && none == 0);
        }
    }
}

#[test]
fn the_picture_holds_the_movement_from_every_side() {
    let mut renderer = Renderer::default();
    let paints = paints(&[], &[]);
    for (movement, shape, scene) in scenes() {
        for yaw in (0..360).step_by(30) {
            for part in [0., 0.25, 0.5] {
                let view = view(&scene, yaw as f32);
                let seconds = part * scene.clip.duration();
                let (picture, _) = renderer.draw(&scene, seconds, view, &paints);
                assert_eq!(picture.pixels.len(), picture.width * picture.height * 4);
                // The faint rim of the shadow may be cut, nothing solid.
                for (index, pixel) in picture.pixels.as_chunks::<4>().0.iter().enumerate() {
                    let x = picture.left + index % picture.width;
                    let y = picture.top + index / picture.width;
                    let edge = x == 0 || y == 0 || x + 1 == view.width || y + 1 == view.height;
                    assert!(
                        !edge || pixel[3] == 0,
                        "{movement:?} {shape:?} at {yaw} leaves the picture"
                    );
                }
            }
        }
    }
}

#[test]
fn a_frame_does_not_depend_on_the_ones_before() {
    let mut used = Renderer::default();
    let paints = paints(&[Muscle::Chest], &[Muscle::Triceps]);
    for (_, _, scene) in scenes() {
        for seconds in [0., 1.7, 3.1] {
            let view = view(&scene, 30. + seconds * 20.);
            let fresh = Renderer::default().draw(&scene, seconds, view, &paints).0;
            let _warm = used.draw(&scene, seconds + 0.4, view, &paints);
            assert_eq!(used.draw(&scene, seconds, view, &paints).0, fresh);
        }
    }
}

#[test]
fn an_empty_view_is_an_empty_picture() {
    let scene = Scene::load(Movement::DumbbellBenchPress, BodyShape::Male).unwrap();
    let nothing = View {
        width: 0,
        height: 0,
        ..view(&scene, 0.)
    };
    let (picture, _) = Renderer::default().draw(&scene, 0., nothing, &paints(&[], &[]));
    assert_eq!(picture, Picture::default());
}

#[test]
fn damaged_files_are_refused() {
    let body = BodyShape::Female.body().unwrap().to_bytes();
    let clip = Movement::SeatedCableRow.clip().unwrap().to_bytes();
    let prop = PropKind::Bench.mesh().unwrap().to_bytes();
    assert_eq!(Body::from_bytes(&body).unwrap().to_bytes(), body);
    assert_eq!(Clip::from_bytes(&clip).unwrap().to_bytes(), clip);
    assert_eq!(PropMesh::from_bytes(&prop).unwrap().to_bytes(), prop);

    assert!(matches!(
        Body::from_bytes(&clip),
        Err(FormatError::WrongTag { .. })
    ));
    assert!(matches!(
        Clip::from_bytes(&[]),
        Err(FormatError::WrongTag { .. })
    ));
    for length in (4..clip.len()).step_by(97) {
        assert_eq!(
            Clip::from_bytes(&clip[..length]).unwrap_err(),
            FormatError::Truncated
        );
    }
    let longer = [prop.as_slice(), &[0]].concat();
    assert_eq!(
        PropMesh::from_bytes(&longer).unwrap_err(),
        FormatError::TrailingBytes(1)
    );
    // A bone that hangs from itself.
    let mut looped = body;
    looped[5] = 0;
    assert_eq!(
        Body::from_bytes(&looped).unwrap_err(),
        FormatError::OutOfRange("parent bone")
    );
}
