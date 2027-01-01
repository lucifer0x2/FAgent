//! Pictures that are made once, on the CPU, and then drawn as images at every zoom and by every
//! backend: what [`crate::effects`] found that a scene needs. A blur has nothing finer than itself,
//! so its picture is small; it takes a fraction of a millisecond, where a filter layer would take
//! that in every frame. Of a picture with fine edges there are smaller ones as well, which are drawn from
//! further away.
//!
//! They belong to one [`Prepared`]. A host keeps them where its backend can draw them, on its
//! [`Shelf`], and calls [`Prepared::make`] before it draws; until a picture is there, the effect is
//! left out. One that was made without a font or an image is made again once that is there, and
//! dropped with the last [`Prepared`] that has it: its [`Keep`] says so to the backend.
use crate::prepared::Prepared;
use crate::resources::Image;
use fagent_layout::SceneNode;
use std::borrow::Cow;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use vello_common::kurbo::{Affine, Point, Rect};
use vello_common::paint::{self, ImageSource, PaintType};
use vello_common::peniko::{Extend, ImageQuality, ImageSampler};
use vello_common::TextureId;

#[cfg(feature = "cpu")]
mod drawn;
#[cfg(feature = "cpu")]
mod glass;
#[cfg(feature = "cpu")]
mod growing;
mod last;
#[cfg(feature = "cpu")]
mod make;
#[cfg(feature = "cpu")]
mod ordered;
#[cfg(feature = "cpu")]
mod room;
#[cfg(feature = "cpu")]
mod sampled;
#[cfg(feature = "cpu")]
mod screen;
#[cfg(feature = "cpu")]
mod shrink;
#[cfg(feature = "cpu")]
mod texture;
#[cfg(feature = "export")]
pub(crate) use make::square as paint_picture;
#[cfg(feature = "cpu")]
pub use ordered::Wanted;
#[cfg(feature = "cpu")]
pub(crate) use room::share;
#[cfg(feature = "cpu")]
pub use room::Room;
#[cfg(feature = "cpu")]
pub(crate) use shrink::{halves, longest_side};
#[cfg(feature = "cpu")]
pub use shrink::{shrunk, small_copy};
#[cfg(feature = "export")]
pub use texture::{frequency, OCTAVES};

/// Where a backend keeps its pictures.
pub trait Shelf {
    /// No other shelf has it ([`shelf_id`]), not even that of the same backend after it was set up
    /// anew: pictures of another shelf are never drawn.
    fn id(&self) -> u64;
    /// Puts premultiplied RGBA8 there. The image can be drawn until the last [`Keep`] is gone.
    fn put(
        &mut self,
        rgba: Cow<'_, [u8]>,
        width: u32,
        height: u32,
    ) -> Result<(Image, Keep), String>;
}

/// For a new [`Shelf`].
pub fn shelf_id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// The shelf of `vello_cpu`, which draws pixels from memory.
#[cfg(feature = "cpu")]
#[derive(Clone, Copy, Debug, Default)]
pub struct CpuShelf;

#[cfg(feature = "cpu")]
impl Shelf for CpuShelf {
    fn id(&self) -> u64 {
        0
    }

    fn put(
        &mut self,
        rgba: Cow<'_, [u8]>,
        width: u32,
        height: u32,
    ) -> Result<(Image, Keep), String> {
        let image = crate::resources::pixmap_source(rgba.into_owned(), width, height)?;
        Ok((image, Keep::default()))
    }
}

/// Textures that nothing draws any more, until their backend takes them ([`Bin::take`]).
#[derive(Debug, Default)]
pub struct Bin(Mutex<Vec<TextureId>>);

impl Bin {
    /// Puts `texture` in this bin when it is dropped.
    pub fn keep(self: &Arc<Self>, texture: TextureId) -> Keep {
        Keep(Some((self.clone(), texture)))
    }

    pub fn take(&self) -> Vec<TextureId> {
        std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

/// Held for as long as a picture is drawn.
#[derive(Debug, Default)]
pub struct Keep(Option<(Arc<Bin>, TextureId)>);

impl Drop for Keep {
    fn drop(&mut self) {
        if let Some((bin, texture)) = self.0.take() {
            let mut bin = bin.0.lock().unwrap_or_else(PoisonError::into_inner);
            bin.push(texture);
        }
    }
}

/// One size of a picture.
pub(crate) struct Level {
    image: Image,
    /// Its pixels, when `image` has none and other pictures show it.
    pixels: Option<Image>,
    _keep: Keep,
}

/// One picture.
pub(crate) struct Picture {
    /// At least one, each half as large as the one before. A picture with edges as fine as pixels
    /// would lose some of them where it is drawn smaller. One that stands in for the next version has the same.
    levels: Arc<Vec<Level>>,
    /// What it covers, scene px; for the tile of a paint, from the corner where the tiles begin.
    area: Rect,
    /// How a tile goes on across and down.
    extend: [Extend; 2],
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let image = &self.levels[0].image;
        write!(
            f,
            "Picture({} × {} of {:?})",
            image.width, image.height, self.area
        )
    }
}

/// Where a picture is drawn.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Screen {
    /// Device px per px.
    pub scale: f64,
    /// For another picture.
    pub on_cpu: bool,
}

/// Device px that a pixel of a picture has at least, when there is a smaller one of it.
const FINE: f64 = 0.7;

impl Picture {
    /// To paint its area with, under the transform that maps scene px.
    pub fn paint(&self, alpha: f32, screen: Screen) -> (PaintType, Affine) {
        self.brush(self.area, [Extend::Pad; 2], alpha, screen)
    }

    /// To repeat it from `origin` on.
    pub fn tiles(&self, origin: Point, alpha: f32, screen: Screen) -> (PaintType, Affine) {
        let area = self.area + origin.to_vec2();
        self.brush(area, self.extend, alpha, screen)
    }

    /// To stretch it over `area`.
    pub fn over(&self, area: Rect, alpha: f32, screen: Screen) -> (PaintType, Affine) {
        self.brush(area, [Extend::Pad; 2], alpha, screen)
    }

    fn brush(
        &self,
        area: Rect,
        extend: [Extend; 2],
        alpha: f32,
        screen: Screen,
    ) -> (PaintType, Affine) {
        let is_fine =
            |level: &&Level| area.width() * screen.scale >= FINE * f64::from(level.image.width);
        let level = self.levels.iter().find(is_fine);
        let level = level.unwrap_or(self.levels.last().expect("at least one"));
        let image = level.pixels.as_ref().filter(|_| screen.on_cpu);
        brush(image.unwrap_or(&level.image), area, extend, alpha)
    }

    /// Whether `vello_cpu` can draw it, in each of its sizes.
    fn has_pixels(&self) -> bool {
        let has = |level: &Level| {
            level.pixels.is_some() || matches!(level.image.source, ImageSource::Pixmap(_))
        };
        self.levels.iter().all(has)
    }

    /// The largest one, and what it covers.
    #[cfg(feature = "export")]
    pub fn whole(&self) -> (&Image, Rect) {
        (&self.levels[0].image, self.area)
    }

    fn bytes(&self) -> usize {
        let of = |image: &Image| image.width as usize * image.height as usize * 4;
        let levels = self.levels.iter();
        let levels = levels.map(|level| of(&level.image) + level.pixels.as_ref().map_or(0, of));
        levels.sum()
    }
}

/// `image` over `area`, which goes on as `extend` says, across and down.
fn brush(image: &Image, area: Rect, extend: [Extend; 2], alpha: f32) -> (PaintType, Affine) {
    let paint = paint::Image {
        image: image.source.clone(),
        sampler: ImageSampler {
            x_extend: extend[0],
            y_extend: extend[1],
            quality: ImageQuality::Medium,
            alpha,
        },
    };
    let (x, y) = (
        area.width() / f64::from(image.width),
        area.height() / f64::from(image.height),
    );
    let at = Affine::translate(area.origin().to_vec2()) * Affine::scale_non_uniform(x, y);
    (PaintType::Image(paint), at)
}

/// The pictures there are, by [`crate::effects::Effects::items`].
#[derive(Debug, Default)]
pub(crate) struct Pictures(Mutex<Made>);

#[derive(Debug, Default)]
struct Made {
    /// [`Shelf::id`] of the shelf they are on.
    shelf: u64,
    slots: Vec<Slot>,
    /// How often some of them were dropped. What was ordered before that is not made, or not kept: it may be without
    /// one that shows in it.
    #[cfg(feature = "cpu")]
    drops: u64,
    #[cfg(feature = "cpu")]
    room: Room,
}

impl Made {
    /// Drops all of them.
    fn clear(&mut self) {
        self.slots.clear();
        #[cfg(feature = "cpu")]
        {
            self.drops += 1;
        }
    }
}

/// The place of one picture.
#[derive(Debug, Default)]
struct Slot {
    picture: Option<Arc<Picture>>,
    /// Of when it was made, or when that came to nothing: there is nothing to see, or the shelf did not take
    /// it. It is not tried again before that is another one.
    tried: Option<Try>,
    /// Of the version of the frame before this one, until it is tried ([`Prepared::follow`]).
    last: Option<Arc<Picture>>,
    /// Another thread is at it.
    #[cfg(feature = "cpu")]
    begun: Option<Try>,
    /// And a view shows it, which is to be drawn again when it is done.
    #[cfg(feature = "cpu")]
    awaited: bool,
    /// That has made it, as pixels, or there is nothing to see. It stays until it is on the shelf: others may show it.
    #[cfg(feature = "cpu")]
    waiting: Option<(Try, Option<Arc<Picture>>)>,
}

/// What a picture was made with.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Try {
    /// [`crate::missing::Missing::key`].
    missing: u64,
    /// Pixels there were for it: infinite when it needed no more.
    pixels: f64,
    /// Pixels per px of those that show in it, if they have more at another zoom ([`crate::effects::Item::shows_follower`]).
    within: f64,
}

impl Pictures {
    fn with<R>(&self, f: impl FnOnce(&mut Made) -> R) -> R {
        f(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// The one of `item`, when there is one that `screen` can show. Pixels are only kept of those that
    /// another picture needs ([`crate::effects::Item::within`]). The canvas of that is a little larger, and what
    /// lies there is drawn as if its own picture were still to be made.
    pub fn get(&self, item: usize, screen: Screen) -> Option<Arc<Picture>> {
        self.with(|made| {
            let slot = made.slots.get(item)?;
            let Slot { picture, last, .. } = slot;
            match screen.on_cpu {
                // Nor does anything of the version before go into a new one.
                true => {
                    #[cfg(feature = "cpu")]
                    let picture = slot.waiting.as_ref().map_or(picture, |waiting| &waiting.1);
                    picture.as_ref().filter(|picture| picture.has_pixels())
                }
                false => picture.as_ref().or(last.as_ref()),
            }
            .cloned()
        })
    }

    /// Whether that of `item` was tried like this.
    #[cfg(feature = "cpu")]
    fn is_tried(&self, item: usize, like: Try) -> bool {
        self.with(|made| made.slots.get(item)?.tried) == Some(like)
    }

    /// Whether there is one, by item.
    #[cfg(feature = "cpu")]
    fn there(&self) -> Vec<bool> {
        let of = |slot: &Slot| slot.picture.is_some() || slot.last.is_some();
        self.with(|made| made.slots.iter().map(of).collect())
    }

    /// Of the pictures, wherever they are.
    pub fn bytes(&self) -> usize {
        let of = |slot: &Slot| -> usize {
            let all = slot.picture.iter().chain(&slot.last);
            #[cfg(feature = "cpu")]
            let all = all.chain(slot.waiting.iter().flat_map(|waiting| &waiting.1));
            all.map(|picture| picture.bytes()).sum()
        };
        self.with(|made| made.slots.iter().map(of).sum())
    }

    pub fn heap_bytes(&self) -> usize {
        self.with(|made| made.slots.capacity() * size_of::<Slot>())
    }
}

/// What one [`Prepared::make`] did.
#[derive(Clone, Debug, Default)]
pub struct Making {
    /// Where new pictures show, or one no longer does, scene px.
    pub shown: Vec<Rect>,
    /// There was no time for all of them.
    pub left: bool,
    /// The shelf did not take one; it is left out, and only named this once.
    pub failed: Option<String>,
}

impl Prepared {
    /// Whether any picture is needed for what this was built from.
    pub fn has_effects(&self) -> bool {
        !self.effects.items.is_empty()
    }

    /// The images whose pixels [`Prepared::make`] needs on the CPU ([`Resources::add_copy`]).
    /// `nodes` is the list this was built from.
    pub fn copied_images<'a>(&self, nodes: &'a [SceneNode]) -> Vec<Cow<'a, str>> {
        self.effects.images(nodes, self)
    }

    /// Bytes of the pictures there are.
    pub fn picture_bytes(&self) -> usize {
        self.effects.made.bytes()
    }

    /// Drops every picture. They are made again when they are next needed.
    pub fn drop_pictures(&self) {
        self.effects.made.with(Made::clear);
    }
}
