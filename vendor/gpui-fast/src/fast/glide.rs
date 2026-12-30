// Added by Velo.
//! A part of the window that slides to its place while what stood there
//! slides out, without either being built, laid out or painted again.
//!
//! What a [`Glide`] holds is painted where it will come to rest, so input
//! meets it there from the first frame and retained subtrees inside it stay
//! as they are. Only the finished scene is moved, where rounded clips are put
//! together ([`crate::fast::rounded_clip_scene`]); the paint operations keep
//! the resting places. What leaves is a [`Still`]: the primitives the last
//! frame drew. A frame in between costs a pass over the primitives on screen.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
};

use crate::{
    Bounds, ContentMask, Pixels, Point, RenderImage, ScaledPixels, Scene, Window,
    decode_layer_tile,
    fast::{
        layers::scene::translate_primitive,
        rounded_clip::{ClipOperation, record},
    },
    scene::{PaintOperation, Primitive},
};

/// Where the content painted with [`Window::paint_glide`] is drawn, and what
/// is drawn beside it. Cloning it gives the same one.
#[derive(Clone)]
pub struct Glide(Rc<State>);

struct State {
    id: u32,
    moved: Cell<Point<ScaledPixels>>,
    leaving: RefCell<Option<(Still, Point<ScaledPixels>)>>,
    /// Images dropped while the still may show them.
    dropped: RefCell<Vec<Arc<RenderImage>>>,
}

/// What a part of the window looked like in the last frame.
#[derive(Clone)]
pub struct Still(Rc<[PaintOperation]>);

impl Default for Glide {
    fn default() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        Self(Rc::new(State {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            moved: Cell::default(),
            leaving: RefCell::default(),
            dropped: RefCell::default(),
        }))
    }
}

impl Glide {
    /// Draw `still` beside the content until [`Glide::rest`].
    pub fn leave(&self, still: Still) {
        *self.0.leaving.borrow_mut() = Some((still, Point::default()));
    }

    /// Draw the content `content` away from its place and the still `still`
    /// away from where it was taken, both to whole device pixels. The next
    /// frame shows it, whatever is drawn again in it.
    pub fn set(&self, content: Point<Pixels>, still: Point<Pixels>, window: &Window) {
        let scale = window.scale_factor();
        let whole = |value: Pixels| ScaledPixels((f32::from(value) * scale).round());
        self.set_in_device_pixels(content.map(whole), still.map(whole));
    }

    pub(crate) fn set_in_device_pixels(
        &self,
        content: Point<ScaledPixels>,
        still: Point<ScaledPixels>,
    ) {
        self.0.moved.set(content);
        if let Some((_, moved)) = &mut *self.0.leaving.borrow_mut() {
            *moved = still;
        }
    }

    /// Draw the content in its place, and nothing else.
    pub fn rest(&self) {
        self.0.moved.set(Point::default());
        self.0.leaving.borrow_mut().take();
    }

    /// Whether a still is held.
    pub fn has_still(&self) -> bool {
        self.0.leaving.borrow().is_some()
    }

    pub(crate) fn id(&self) -> u32 {
        self.0.id
    }

    /// Where the content is drawn, clipped to `area`, if not in its place.
    pub(crate) fn placed(&self, area: Bounds<ScaledPixels>) -> Option<Placed> {
        let delta = self.0.moved.get();
        (delta != Point::default()).then_some(Placed { delta, area })
    }

    /// The still's operations where they are drawn, clipped to `area`.
    pub(crate) fn leaving(&self, area: Bounds<ScaledPixels>) -> Vec<PaintOperation> {
        self.0
            .leaving
            .borrow()
            .as_ref()
            .map(|(still, delta)| {
                let placed = Placed {
                    delta: *delta,
                    area,
                };
                still.0.iter().map(|op| placed.operation(op)).collect()
            })
            .unwrap_or_default()
    }
}

/// A move and a clip on the way from paint operations to a scene.
#[derive(Clone, Copy)]
pub(crate) struct Placed {
    delta: Point<ScaledPixels>,
    area: Bounds<ScaledPixels>,
}

impl Placed {
    pub(crate) fn operation(&self, operation: &PaintOperation) -> PaintOperation {
        match operation {
            PaintOperation::Primitive(primitive) => {
                let mut primitive = translate_primitive(primitive, self.delta);
                clip(&mut primitive, &self.area);
                PaintOperation::Primitive(primitive)
            }
            PaintOperation::StartLayer(bounds) => PaintOperation::StartLayer(
                Bounds {
                    origin: bounds.origin + self.delta,
                    size: bounds.size,
                }
                .intersect(&self.area),
            ),
            PaintOperation::EndLayer => PaintOperation::EndLayer,
            PaintOperation::FastRoundedClip(clip) => {
                PaintOperation::FastRoundedClip(clip.translated(self.delta))
            }
        }
    }
}

/// Hands every operation to `push` where it is drawn: what a glide holds moved
/// and clipped, and its still after it. A piece of the still comes with the
/// index at which its glide ends.
pub(crate) fn resolve(
    operations: &[PaintOperation],
    glides: &[Glide],
    mut push: impl FnMut(usize, &PaintOperation),
) {
    // The scopes that are open: the glide's among them, and a clip's `None`.
    let mut open = Vec::new();
    let mut placed: Option<Placed> = None;
    for (index, operation) in operations.iter().enumerate() {
        match operation {
            PaintOperation::FastRoundedClip(ClipOperation::Glide { id, area }) => {
                let glide = glides.iter().find(|glide| glide.id() == *id);
                placed = glide.and_then(|glide| glide.placed(*area));
                open.push(Some((glide, *area)));
                continue;
            }
            PaintOperation::FastRoundedClip(ClipOperation::Begin(_)) => open.push(None),
            PaintOperation::FastRoundedClip(ClipOperation::End) => {
                if let Some((glide, area)) = open.pop().expect("balanced rounded clips") {
                    placed = None;
                    for operation in glide.into_iter().flat_map(|glide| glide.leaving(area)) {
                        push(index, &operation);
                    }
                    continue;
                }
            }
            _ => {}
        }
        match placed {
            Some(placed) => push(index, &placed.operation(operation)),
            None => push(index, operation),
        }
    }
}

fn clip(primitive: &mut Primitive, area: &Bounds<ScaledPixels>) {
    let mask = match primitive {
        Primitive::Shadow(shadow) => &mut shadow.content_mask,
        Primitive::Quad(quad) => &mut quad.content_mask,
        Primitive::Path(path) => return path.clip_content_mask(area),
        Primitive::Underline(underline) => &mut underline.content_mask,
        Primitive::MonochromeSprite(sprite) => &mut sprite.content_mask,
        Primitive::SubpixelSprite(sprite) => &mut sprite.content_mask,
        Primitive::PolychromeSprite(sprite) => &mut sprite.content_mask,
        Primitive::Surface(surface) => &mut surface.content_mask,
        Primitive::NativeView(view) => &mut view.content_mask,
    };
    mask.bounds = mask.bounds.intersect(area);
}

impl Still {
    /// What `glide` drew in the finished `scene`, as it stood on screen:
    /// its content, and with `whole` the still beside it too.
    pub(crate) fn of(scene: &Scene, glide: &Glide, whole: bool) -> Option<Self> {
        let operations = &scene.paint_operations;
        let (start, area) = operations
            .iter()
            .enumerate()
            .find_map(|(at, op)| match op {
                PaintOperation::FastRoundedClip(ClipOperation::Glide { id, area })
                    if *id == glide.id() =>
                {
                    Some((at + 1, *area))
                }
                _ => None,
            })?;
        let placed = glide.placed(area).unwrap_or(Placed {
            delta: Point::default(),
            area,
        });
        let mut taken = Vec::new();
        let mut open = 0;
        let mut at = start;
        loop {
            let operation = operations.get(at)?;
            match operation {
                PaintOperation::FastRoundedClip(ClipOperation::End) if open == 0 => break,
                PaintOperation::FastRoundedClip(ClipOperation::End) => open -= 1,
                PaintOperation::FastRoundedClip(_) => open += 1,
                // A scroll layer's tiles show whatever the layer holds when
                // they are drawn: take what it holds now.
                PaintOperation::StartLayer(_) => {
                    if let Some((content, end)) = tiles(scene, at + 1) {
                        taken.extend(content.iter().map(|op| placed.operation(op)));
                        at = end + 1;
                        continue;
                    }
                }
                _ => {}
            }
            taken.push(placed.operation(operation));
            at += 1;
        }
        if whole {
            taken.extend(glide.leaving(area));
        }
        Some(Self(taken.into()))
    }
}

/// The content behind the tiles that `scene` draws from operation `first`
/// on, if there are any, and the operation that ends their layer.
fn tiles(scene: &Scene, first: usize) -> Option<(Vec<PaintOperation>, usize)> {
    let PaintOperation::Primitive(Primitive::PolychromeSprite(sprite)) =
        scene.paint_operations.get(first)?
    else {
        return None;
    };
    let (key, tile) = decode_layer_tile(sprite.tile.texture_id, sprite.tile.tile_id)?;
    let frame = scene
        .layers
        .frames
        .iter()
        .find(|frame| frame.key == key && frame.tile_size != 0)?;
    let end = first
        + scene.paint_operations[first..]
            .iter()
            .position(|op| matches!(op, PaintOperation::EndLayer))?;
    let area = sprite.content_mask.bounds;
    let delta = sprite.bounds.origin - frame.tile_bounds(tile).origin;
    let placed = Placed { delta, area };
    let over = Bounds {
        origin: area.origin - delta,
        size: area.size,
    };
    let content = frame.content.operations_over(over);
    Some((content.map(|op| placed.operation(op)).collect(), end))
}

/// Whether `window` draws a still, whose images no frame paints.
pub(crate) fn draws_still(window: &Window) -> bool {
    [&window.rendered_frame, &window.next_frame]
        .into_iter()
        .flat_map(|frame| &frame.scene.glides)
        .any(Glide::has_still)
}

/// Keeps `image` in the atlas for as long as a still in `window` may show it.
/// Returns whether it does.
pub(crate) fn keep_image(window: &Window, image: &Arc<RenderImage>) -> bool {
    let frames = [&window.rendered_frame, &window.next_frame];
    let glide = frames
        .into_iter()
        .flat_map(|frame| &frame.scene.glides)
        .find(|glide| glide.has_still());
    if let Some(glide) = glide {
        glide.0.dropped.borrow_mut().push(image.clone());
    }
    glide.is_some()
}

impl Scene {
    pub(crate) fn add_glide(&mut self, glide: &Glide) {
        if self.glides.iter().all(|known| known.id() != glide.id()) {
            self.glides.push(glide.clone());
        }
    }
}

impl Window {
    /// Paints with `paint` what `glide` moves, clipped to `area` while it
    /// moves. Glides do not go inside one another.
    pub fn paint_glide(
        &mut self,
        glide: &Glide,
        area: Bounds<Pixels>,
        paint: impl FnOnce(&mut Self),
    ) {
        if !glide.has_still() {
            for image in glide.0.dropped.take() {
                let _ = self.drop_image(image);
            }
        }
        let mask = ContentMask { bounds: area };
        let area =
            self.with_content_mask(Some(mask), |window| window.snapped_content_mask().bounds);
        let scene = &mut self.next_frame.scene;
        scene.add_glide(glide);
        let id = glide.id();
        record(scene, ClipOperation::Glide { id, area });
        paint(self);
        record(&mut self.next_frame.scene, ClipOperation::End);
    }

    /// What `glide` drew in the last frame, with `whole` the still it drew
    /// as well. `None` if it was not in that frame.
    pub fn still_of(&self, glide: &Glide, whole: bool) -> Option<Still> {
        Still::of(&self.rendered_frame.scene, glide, whole)
    }
}
