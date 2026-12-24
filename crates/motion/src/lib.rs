//! Exercise movements in three dimensions.
//!
//! The packed assets (two bodies, one clip per exercise, the gym equipment)
//! are built from `tools/motion` by `tools/motion-pack` and embedded here.
//! [`Scene`] puts a body, a clip and its equipment together; [`Renderer`]
//! poses and draws one instant of it into pixels on one thread, with a depth
//! buffer, so limbs, equipment and torso cover each other correctly.
//!
//! No I/O and no user interface: colours come in as [`Paints`].

mod format;
mod library;
pub mod math;
mod mesh;
mod raster;
mod render;

pub use format::FormatError;
pub use library::{BodyShape, Footprint, Movement, PropKind, Scene};
pub use mesh::{
    Body, Clip, Framing, Joint, PropMaterial, PropMesh, PropTrack, Run, Surface, TrackQuat,
    TrackVec, Vertex,
};
pub use render::{Paints, Picture, Renderer, Rgb, Timing, View};
