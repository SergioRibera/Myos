//! The movements the app ships, read on first use and shared afterwards.

use std::sync::{Arc, LazyLock};

use myos_core::exercise::ExerciseId;
use myos_core::starter::catalog_exercise_id;

use crate::format::FormatError;
use crate::math::point;
use crate::mesh::{Body, Clip, PropMesh};

/// The two bodies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BodyShape {
    /// The female body.
    Female,
    /// The male body.
    Male,
}

/// The gym equipment, by its number in the packed clips.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PropKind {
    /// Flat bench.
    Bench,
    /// Low pulley with seat and foot plates.
    CableStation,
    /// Dumbbell.
    Dumbbell,
    /// V grip of a cable.
    VHandle,
}

impl PropKind {
    /// Every piece, in number order.
    pub const ALL: [Self; 4] = [
        Self::Bench,
        Self::CableStation,
        Self::Dumbbell,
        Self::VHandle,
    ];

    /// The name of its files.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::Bench => "bench",
            Self::CableStation => "cable_station",
            Self::Dumbbell => "dumbbell",
            Self::VHandle => "v_handle",
        }
    }
}

/// An exercise the app can show moving.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Movement {
    /// Bodyweight squat.
    BodyweightSquat,
    /// Seated cable row.
    SeatedCableRow,
    /// Dumbbell bench press.
    DumbbellBenchPress,
}

type Parsed<T> = LazyLock<Result<Arc<T>, FormatError>>;

macro_rules! packed {
    ($type:ty, $file:literal) => {{
        static PARSED: Parsed<$type> = LazyLock::new(|| {
            <$type>::from_bytes(include_bytes!(concat!("../assets/", $file))).map(Arc::new)
        });
        PARSED.clone()
    }};
}

impl BodyShape {
    /// The body, shared by every scene.
    pub fn body(self) -> Result<Arc<Body>, FormatError> {
        match self {
            Self::Female => packed!(Body, "female.body"),
            Self::Male => packed!(Body, "male.body"),
        }
    }
}

impl PropKind {
    /// The mesh, shared by every scene.
    pub fn mesh(self) -> Result<Arc<PropMesh>, FormatError> {
        match self {
            Self::Bench => packed!(PropMesh, "bench.prop"),
            Self::CableStation => packed!(PropMesh, "cable_station.prop"),
            Self::Dumbbell => packed!(PropMesh, "dumbbell.prop"),
            Self::VHandle => packed!(PropMesh, "v_handle.prop"),
        }
    }
}

impl Movement {
    /// Every movement.
    pub const ALL: [Self; 3] = [
        Self::BodyweightSquat,
        Self::SeatedCableRow,
        Self::DumbbellBenchPress,
    ];

    /// The slug of the exercise in the catalog.
    #[must_use]
    pub const fn slug(self) -> &'static str {
        match self {
            Self::BodyweightSquat => "bodyweight-squat",
            Self::SeatedCableRow => "seated-cable-rows",
            Self::DumbbellBenchPress => "dumbbell-bench-press",
        }
    }

    /// The movement of a catalog exercise, when there is one.
    #[must_use]
    pub fn of(exercise: ExerciseId) -> Option<Self> {
        static IDS: LazyLock<[(ExerciseId, Movement); 3]> = LazyLock::new(|| {
            Movement::ALL.map(|movement| (catalog_exercise_id(movement.slug()), movement))
        });
        IDS.iter()
            .find(|(id, _)| *id == exercise)
            .map(|&(_, movement)| movement)
    }

    /// The clip, shared by every scene.
    pub fn clip(self) -> Result<Arc<Clip>, FormatError> {
        match self {
            Self::BodyweightSquat => packed!(Clip, "bodyweight-squat.clip"),
            Self::SeatedCableRow => packed!(Clip, "seated-cable-rows.clip"),
            Self::DumbbellBenchPress => packed!(Clip, "dumbbell-bench-press.clip"),
        }
    }
}

/// What touches the floor at the start of `clip`, with a margin.
fn footprint(body: &Body, clip: &Clip, props: &[Arc<PropMesh>]) -> Footprint {
    /// How high above the floor still counts, metres.
    const TOUCHING: f32 = 0.08;
    const MARGIN: f32 = 0.16;
    let mut bones = Vec::new();
    clip.pose(body, 0., &mut bones);
    let feet = body
        .vertices
        .iter()
        .zip(&body.influences)
        .filter_map(|(vertex, influences)| {
            let bone = bones.get(usize::from(influences[0].0))?;
            Some(point(bone, vertex.position))
        });
    let stands = clip.props.iter().zip(props).flat_map(|(track, mesh)| {
        let place = clip.place(track, 0.);
        mesh.vertices
            .iter()
            .map(move |vertex| point(&place, vertex.position))
    });
    let (mut low, mut high) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
    for [x, y, z] in feet.chain(stands) {
        if y < TOUCHING {
            low = [low[0].min(x), low[1].min(z)];
            high = [high[0].max(x), high[1].max(z)];
        }
    }
    if low[0] > high[0] {
        return Footprint {
            center: [0.; 2],
            half: [0.; 2],
        };
    }
    Footprint {
        center: std::array::from_fn(|i| f32::midpoint(low[i], high[i])),
        half: std::array::from_fn(|i| (high[i] - low[i]) / 2. + MARGIN),
    }
}

/// A body, a movement and its equipment.
#[derive(Debug, Clone)]
pub struct Scene {
    /// Who moves.
    pub body: Arc<Body>,
    /// How.
    pub clip: Arc<Clip>,
    /// The mesh of each of the clip's [`Clip::props`].
    pub props: Vec<Arc<PropMesh>>,
    /// The part of the floor it stands on.
    pub shadow: Footprint,
}

/// An ellipse on the floor, metres.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Footprint {
    /// Its middle, `x` and `z`.
    pub center: [f32; 2],
    /// Half its size along `x` and `z`.
    pub half: [f32; 2],
}

impl Scene {
    /// Put `movement` together for `shape`. The first use of each file reads
    /// it, about a millisecond for a body: call it off the UI thread.
    pub fn load(movement: Movement, shape: BodyShape) -> Result<Self, FormatError> {
        let clip = movement.clip()?;
        let props = clip
            .props
            .iter()
            .map(|track| {
                PropKind::ALL
                    .get(usize::from(track.prop))
                    .ok_or(FormatError::UnknownProp(track.prop))?
                    .mesh()
            })
            .collect::<Result<Vec<_>, _>>()?;
        let body = shape.body()?;
        let shadow = footprint(&body, &clip, &props);
        Ok(Self {
            body,
            clip,
            props,
            shadow,
        })
    }
}
