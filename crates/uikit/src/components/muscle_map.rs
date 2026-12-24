//! Anatomical body map (Penpot component `Mapa muscular`): one view at a
//! time, front or back (decision 4B), muscles filled by how much they were
//! trained, deficits outlined dashed, excess filled coral.

mod outlines;

use std::cell::{OnceCell, RefCell};
use std::rc::Rc;

use freya::engine::prelude::{Canvas, Matrix, Paint, PaintStyle, Path, PathBuilder, PathEffect};
use freya::prelude::*;
use skia_safe::PathOp;
use skia_safe::path_utils::fill_path_with_paint;

use crate::motion::use_fade_on_change;
use crate::theme::use_theme;
use crate::tokens::{Palette, Stroke};

/// Drawable regions of the map. The domain maps its muscles and subzones
/// onto these; [`BodyRegion::Head`] and [`BodyRegion::Knees`] are body
/// silhouette, never highlighted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BodyRegion {
    /// Silhouette only.
    Head,
    /// Neck.
    Neck,
    /// Trapezius.
    Trapezius,
    /// Front (anterior) deltoids.
    FrontDeltoids,
    /// Rear (posterior) deltoids.
    BackDeltoids,
    /// Pectorals.
    Chest,
    /// Biceps.
    Biceps,
    /// Triceps.
    Triceps,
    /// Forearms.
    Forearms,
    /// Rectus abdominis.
    Abs,
    /// Obliques.
    Obliques,
    /// Lats and rhomboids.
    UpperBack,
    /// Erectors.
    LowerBack,
    /// Glutes.
    Glutes,
    /// Hip abductors.
    Abductors,
    /// Hip adductors.
    Adductors,
    /// Quadriceps.
    Quadriceps,
    /// Hamstrings.
    Hamstrings,
    /// Silhouette only.
    Knees,
    /// Gastrocnemius.
    Calves,
    /// Soleus.
    Soleus,
    /// Lateral (middle) deltoids: the outer cap of the shoulder, seen in
    /// both views.
    LateralDeltoids,
}

impl BodyRegion {
    /// Number of regions.
    pub const COUNT: usize = 22;

    /// Whether the region is a muscle (can be highlighted and pressed).
    #[must_use]
    pub const fn is_muscle(self) -> bool {
        !matches!(self, Self::Head | Self::Knees)
    }

    const fn index(self) -> usize {
        self as usize
    }
}

/// Which side of the body is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BodyView {
    /// Anterior view.
    #[default]
    Front,
    /// Posterior view.
    Back,
}

impl BodyView {
    /// The other side, for the "Girar" button.
    #[must_use]
    pub const fn flipped(self) -> Self {
        match self {
            Self::Front => Self::Back,
            Self::Back => Self::Front,
        }
    }

    const fn shapes(self) -> &'static [Shape] {
        match self {
            Self::Front => outlines::FRONT,
            Self::Back => outlines::BACK,
        }
    }
}

/// Body side, anatomical: the person's own left and right. In the front
/// view the person's left is on the viewer's right.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    /// The person's left.
    Left,
    /// The person's right.
    Right,
}

impl Side {
    /// Both sides, left first.
    pub const BOTH: [Self; 2] = [Self::Left, Self::Right];

    const fn index(self) -> usize {
        match self {
            Self::Left => 0,
            Self::Right => 1,
        }
    }
}

/// How one region is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RegionState {
    /// Fill step of the volume ramp, `0` (untrained) to `3` (on target).
    /// Values above 3 draw as 3.
    Load(u8),
    /// Below range: current load fill plus a dashed outline.
    Deficit(u8),
    /// Above range: coral fill.
    Excess,
    /// Any color: muscle-group legends, exercise previews, comparisons.
    /// Pick it from the palette so it works in both appearances.
    Custom(Color),
    /// Nothing logged yet.
    #[default]
    Empty,
}

impl RegionState {
    const fn fill(self, palette: &Palette) -> Color {
        match self {
            Self::Load(step) | Self::Deficit(step) => {
                palette.map_levels[if step > 3 { 3 } else { step as usize }]
            }
            Self::Excess => palette.excess,
            Self::Custom(color) => color,
            Self::Empty => palette.map_levels[0],
        }
    }
}

/// State of every region on each side. Unset regions are
/// [`RegionState::Empty`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MuscleMapState([[RegionState; 2]; BodyRegion::COUNT]);

impl Default for MuscleMapState {
    fn default() -> Self {
        Self([[RegionState::Empty; 2]; BodyRegion::COUNT])
    }
}

impl MuscleMapState {
    /// Set `region` to `state` on both sides.
    #[must_use]
    pub const fn with(self, region: BodyRegion, state: RegionState) -> Self {
        self.with_side(region, Side::Left, state)
            .with_side(region, Side::Right, state)
    }

    /// Set `region` to `state` on one `side` only, for unilateral work and
    /// left / right imbalances.
    #[must_use]
    pub const fn with_side(mut self, region: BodyRegion, side: Side, state: RegionState) -> Self {
        self.0[region.index()][side.index()] = state;
        self
    }

    /// State of `region` on `side`.
    #[must_use]
    pub const fn get(&self, region: BodyRegion, side: Side) -> RegionState {
        self.0[region.index()][side.index()]
    }
}

impl FromIterator<(BodyRegion, RegionState)> for MuscleMapState {
    fn from_iter<I: IntoIterator<Item = (BodyRegion, RegionState)>>(iter: I) -> Self {
        iter.into_iter()
            .fold(Self::default(), |map, (region, state)| {
                map.with(region, state)
            })
    }
}

impl FromIterator<(BodyRegion, Side, RegionState)> for MuscleMapState {
    fn from_iter<I: IntoIterator<Item = (BodyRegion, Side, RegionState)>>(iter: I) -> Self {
        iter.into_iter()
            .fold(Self::default(), |map, (region, side, state)| {
                map.with_side(region, side, state)
            })
    }
}

/// The muscle under a click or tap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MuscleHit {
    /// Region pressed.
    pub region: BodyRegion,
    /// Side pressed.
    pub side: Side,
}

/// One outline polygon in the 1000 × 2000 model box.
#[derive(Debug)]
struct Shape {
    region: BodyRegion,
    points: &'static [(f32, f32)],
}

impl Shape {
    /// Anatomical side: polygons never cross the midline (only the head
    /// does, and it is not a muscle), so the mean x decides.
    fn side(&self, view: BodyView) -> Side {
        #[expect(
            clippy::cast_precision_loss,
            reason = "polygons have a handful of points"
        )]
        let count = self.points.len() as f32;
        let viewer_left = self.points.iter().map(|(x, _)| x).sum::<f32>() / count < MODEL.0 / 2.;
        match (view, viewer_left) {
            (BodyView::Front, true) | (BodyView::Back, false) => Side::Right,
            (BodyView::Front, false) | (BodyView::Back, true) => Side::Left,
        }
    }

    /// Closed Catmull-Rom spline through the polygon corners, so the
    /// low-poly outlines read as muscle bellies.
    fn path(&self) -> Path {
        let points = self.points;
        let n = points.len();
        let at = |i: usize| points[i % n];
        let mut builder = PathBuilder::new();
        builder.move_to(at(0));
        for i in 0..n {
            let (p0, p1, p2, p3) = (at(i + n - 1), at(i), at(i + 1), at(i + 2));
            builder.cubic_to(
                (p1.0 + (p2.0 - p0.0) / 6., p1.1 + (p2.1 - p0.1) / 6.),
                (p2.0 - (p3.0 - p1.0) / 6., p2.1 - (p3.1 - p1.1) / 6.),
                p2,
            );
        }
        builder.close();
        builder.detach()
    }
}

/// Model box size.
const MODEL: (f32, f32) = (1000., 2000.);
/// Silhouette stroke in model units: thick enough to merge the polygons
/// into one body outline.
const SILHOUETTE_STROKE: f32 = 26.;

/// Uniform scale and offset that fit the model box, with the silhouette's
/// stroke around it, centered in `size`.
fn fit(size: Size2D) -> (f32, (f32, f32)) {
    let scale = (size.width / (MODEL.0 + SILHOUETTE_STROKE))
        .min(size.height / (MODEL.1 + SILHOUETTE_STROKE));
    let offset = (
        (MODEL.0.mul_add(-scale, size.width)) / 2.,
        (MODEL.1.mul_add(-scale, size.height)) / 2.,
    );
    (scale, offset)
}

/// Body map of one view; every region paints on its own, per side.
///
/// Colors come from a [`MuscleMapState`]. Default size follows the proposal (220 × 420); set
/// `.width(..)` / `.height(..)` to resize, the drawing keeps its aspect.
///
/// ```rust,no_run
/// # use freya::prelude::*;
/// # use myos_uikit::{BodyRegion, BodyView, MuscleMap, MuscleMapState, RegionState, Side};
/// fn app() -> impl IntoElement {
///     let state = MuscleMapState::default()
///         .with(BodyRegion::Chest, RegionState::Load(3))
///         .with(BodyRegion::Hamstrings, RegionState::Deficit(1))
///         .with_side(BodyRegion::Calves, Side::Left, RegionState::Load(2));
///     MuscleMap::new(BodyView::Back).state(state)
/// }
/// ```
#[derive(Clone, PartialEq)]
pub struct MuscleMap {
    view: BodyView,
    state: MuscleMapState,
    on_region_press: Option<EventHandler<MuscleHit>>,
    on_region_hover: Option<EventHandler<Option<MuscleHit>>>,
    layout: LayoutData,
}

impl MuscleMap {
    /// Empty map of `view`.
    #[must_use]
    pub fn new(view: BodyView) -> Self {
        Self {
            view,
            state: MuscleMapState::default(),
            on_region_press: None,
            on_region_hover: None,
            layout: LayoutData::default(),
        }
        .width(Size::px(220.))
        .height(Size::px(420.))
    }

    /// Region states.
    #[must_use]
    pub const fn state(mut self, state: MuscleMapState) -> Self {
        self.state = state;
        self
    }

    /// Called with the muscle and side under a click or tap.
    #[must_use]
    pub fn on_region_press(mut self, on_region_press: impl Into<EventHandler<MuscleHit>>) -> Self {
        self.on_region_press = Some(on_region_press.into());
        self
    }

    /// Called with the muscle under a pointer that moves over the map
    /// (`None` over no muscle, or once it leaves): a fine pointer's hover.
    #[must_use]
    pub fn on_region_hover(
        mut self,
        on_region_hover: impl Into<EventHandler<Option<MuscleHit>>>,
    ) -> Self {
        self.on_region_hover = Some(on_region_hover.into());
        self
    }
}

/// The muscle of `view` at `location` (element px) on a map of `size`.
fn hit_at(view: BodyView, size: Size2D, location: CursorPoint) -> Option<MuscleHit> {
    let (scale, (dx, dy)) = fit(size);
    #[expect(clippy::cast_possible_truncation, reason = "logical px fit in f32")]
    let point = (
        ((location.x as f32) - dx) / scale,
        ((location.y as f32) - dy) / scale,
    );
    view.shapes()
        .iter()
        .rev()
        .find(|shape| shape.region.is_muscle() && shape.path().contains(point))
        .map(|shape| MuscleHit {
            region: shape.region,
            side: shape.side(view),
        })
}

impl LayoutExt for MuscleMap {
    fn layout_mut(&mut self) -> &mut LayoutData {
        &mut self.layout
    }
}

impl ContainerExt for MuscleMap {}

/// A muscle ready to paint, in model units.
struct Muscle {
    region: BodyRegion,
    side: Side,
    fill: Path,
    /// Outline of the line between muscles.
    separator: Path,
    /// Outline of the dashed line of a deficit, made when one is painted.
    dashes: OnceCell<Path>,
}

/// One view of the body ready to paint at one scale. Widening lines into
/// outlines is most of the work of painting the map, and neither the body
/// nor its size changes from one frame to the next.
struct Drawing {
    /// The body's outline: the pieces that could not be merged into one,
    /// normally a single one.
    silhouette: Vec<Path>,
    muscles: Vec<Muscle>,
}

/// Drawings kept: both views at the sizes a screen shows them.
const DRAWINGS: usize = 8;

/// A drawing, by its view and the bits of its scale.
type Kept = ((BodyView, u32), Rc<Drawing>);

thread_local! {
    static READY: RefCell<Vec<Kept>> = const { RefCell::new(Vec::new()) };
}

/// Outline of `path` painted with `paint`, precise enough for `scale`.
fn outline(path: &Path, paint: &Paint, scale: f32) -> Path {
    // Screens have up to about four pixels per logical one.
    let pixels = scale * 4.;
    let mut outline = PathBuilder::new();
    fill_path_with_paint(
        path,
        paint,
        &mut outline,
        None,
        Matrix::scale((pixels, pixels)),
    );
    outline.detach()
}

/// A line of `width` model units.
fn line(width: f32) -> Paint {
    let mut paint = Paint::default();
    paint.set_anti_alias(true);
    paint.set_style(PaintStyle::Stroke);
    paint.set_stroke_width(width);
    paint
}

impl Drawing {
    fn new(view: BodyView, scale: f32) -> Self {
        let mut wide = line(SILHOUETTE_STROKE);
        wide.set_style(PaintStyle::StrokeAndFill);
        let separator = line(Stroke::HAIRLINE / scale);
        let mut silhouette: Vec<Path> = Vec::new();
        let mut muscles = Vec::new();
        for shape in view.shapes() {
            let fill = shape.path();
            let piece = outline(&fill, &wide, scale);
            let merged = silhouette
                .last()
                .and_then(|body| body.op(&piece, PathOp::Union));
            match (silhouette.last_mut(), merged) {
                (Some(body), Some(merged)) => *body = merged,
                _ => silhouette.push(piece),
            }
            if shape.region.is_muscle() {
                muscles.push(Muscle {
                    region: shape.region,
                    side: shape.side(view),
                    separator: outline(&fill, &separator, scale),
                    fill,
                    dashes: OnceCell::new(),
                });
            }
        }
        Self {
            silhouette,
            muscles,
        }
    }

    /// The drawing of `view` at `scale`, made the first time.
    fn ready(view: BodyView, scale: f32) -> Rc<Self> {
        let key = (view, scale.to_bits());
        READY.with_borrow_mut(|ready| {
            if let Some((_, drawing)) = ready.iter().find(|(known, _)| *known == key) {
                return Rc::clone(drawing);
            }
            if ready.len() == DRAWINGS {
                ready.remove(0);
            }
            let drawing = Rc::new(Self::new(view, scale));
            ready.push((key, Rc::clone(&drawing)));
            drawing
        })
    }
}

impl Muscle {
    fn dashes(&self, scale: f32) -> &Path {
        self.dashes.get_or_init(|| {
            let mut dashed = line(Stroke::REGULAR / scale);
            dashed.set_path_effect(PathEffect::dash(&[3. / scale, 3. / scale], 0.));
            outline(&self.fill, &dashed, scale)
        })
    }
}

/// Paint the body: silhouette, muscle fills, separators, deficit outlines.
fn draw(canvas: &Canvas, size: Size2D, view: BodyView, state: &MuscleMapState, palette: &Palette) {
    let (scale, (dx, dy)) = fit(size);
    if scale <= 0. {
        return;
    }
    let drawing = Drawing::ready(view, scale);
    canvas.save();
    // The canvas arrives translated to the element origin, in logical px.
    canvas.translate((dx, dy));
    canvas.scale((scale, scale));

    let mut paint = Paint::default();
    paint.set_anti_alias(true);
    let mut fill = |path: &Path, color: Color| {
        paint.set_color(color);
        canvas.draw_path(path, &paint);
    };
    for piece in &drawing.silhouette {
        fill(piece, palette.map_silhouette);
    }
    for muscle in &drawing.muscles {
        let region_state = state.get(muscle.region, muscle.side);
        fill(&muscle.fill, region_state.fill(palette));
        fill(&muscle.separator, palette.ground);
        if let RegionState::Deficit(_) = region_state {
            fill(muscle.dashes(scale), palette.deficit);
        }
    }
    canvas.restore();
}

impl Component for MuscleMap {
    fn render(&self) -> impl IntoElement {
        let palette = use_theme().palette;
        let view = self.view;
        let state = self.state;
        let painter = RenderCallback::new(move |ctx: &mut FillRenderContext| {
            if let RenderTarget::Background { canvas, .. } = &ctx.target {
                draw(canvas, ctx.size, view, &state, palette);
            }
        });
        let mut size = use_state(Size2D::default);
        // "Girar" swaps the drawing in place: a short crossfade keeps it
        // from flashing.
        let opacity = use_fade_on_change(&view, 0.3);
        rect()
            .layout(self.layout.clone())
            .background(painter)
            .opacity(opacity)
            .on_sized(move |e: Event<SizedEventData>| size.set_if_modified(e.area.size))
            .a11y_role(AccessibilityRole::Image)
            .maybe(self.on_region_press.is_some(), |el| {
                el.cursor(CursorIcon::Pointer)
            })
            .map(self.on_region_press.clone(), |el, handler| {
                el.on_press(move |e: Event<PressEventData>| {
                    let location = match e.data() {
                        PressEventData::Mouse(data) => data.element_location,
                        PressEventData::Touch(data) => data.element_location,
                        PressEventData::Keyboard(_) | PressEventData::Accessibility(_) => return,
                    };
                    if let Some(hit) = hit_at(view, *size.read(), location) {
                        handler.call(hit);
                    }
                })
            })
            .map(self.on_region_hover.clone(), |el, handler| {
                let leave = handler.clone();
                el.on_pointer_move(move |e: Event<PointerEventData>| {
                    if let PointerEventData::Mouse(data) = e.data() {
                        handler.call(hit_at(view, *size.read(), data.element_location));
                    }
                })
                .on_pointer_leave(move |_| leave.call(None))
            })
    }
}
