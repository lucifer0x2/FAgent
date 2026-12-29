//! Pictures that are made once, on the CPU, and then drawn as images at every zoom and by every
//! backend: what [`crate::effects`] found that a scene needs. A blur has nothing finer than itself,
//! so its picture is small; it takes a fraction of a millisecond, where a filter layer would take
//! that in every frame.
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
use vello_common::kurbo::{Affine, Rect};
use vello_common::paint::{self, PaintType};
use vello_common::peniko::{Extend, ImageQuality, ImageSampler};
use vello_common::TextureId;

#[cfg(feature = "cpu")]
mod make;
#[cfg(feature = "cpu")]
mod shrink;
#[cfg(feature = "cpu")]
pub(crate) use shrink::halves;
#[cfg(feature = "cpu")]
pub use shrink::{shrunk, small_copy};

/// Where a backend keeps its pictures.
pub trait Shelf {
    /// No other shelf has it ([`shelf_id`]), not even that of the same backend after it was set up
    /// anew: pictures of another shelf are never drawn.
    fn id(&self) -> u64;
    /// Puts premultiplied RGBA8 there. The image can be drawn until the last [`Keep`] is gone.
    fn put(&mut self, rgba: Vec<u8>, width: u32, height: u32) -> Result<(Image, Keep), String>;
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

    fn put(&mut self, rgba: Vec<u8>, width: u32, height: u32) -> Result<(Image, Keep), String> {
        let image = crate::resources::pixmap_source(rgba, width, height)?;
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

/// One picture.
pub(crate) struct Picture {
    image: Image,
    /// Its pixels, when `image` has none and other pictures show it.
    pixels: Option<Image>,
    /// What it covers, scene px.
    area: Rect,
    /// [`crate::missing::Missing::key`] of when it was made.
    missing: u64,
    _keep: Keep,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (width, height) = (self.image.width, self.image.height);
        write!(f, "Picture({width} × {height} of {:?})", self.area)
    }
}

impl Picture {
    /// To paint `area` with, under the transform that maps scene px. `on_cpu` is for another
    /// picture.
    pub fn paint(&self, alpha: f32, on_cpu: bool) -> (PaintType, Affine) {
        let image = self.pixels.as_ref().filter(|_| on_cpu);
        let image = image.unwrap_or(&self.image);
        brush(image, self.area, Extend::Pad, alpha)
    }

    fn bytes(&self) -> usize {
        let of = |image: &Image| image.width as usize * image.height as usize * 4;
        of(&self.image) + self.pixels.as_ref().map_or(0, of)
    }
}

/// `image` over `area`.
fn brush(image: &Image, area: Rect, extend: Extend, alpha: f32) -> (PaintType, Affine) {
    let paint = paint::Image {
        image: image.source.clone(),
        sampler: ImageSampler {
            x_extend: extend,
            y_extend: extend,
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
    pictures: Vec<Option<Arc<Picture>>>,
}

impl Pictures {
    fn with<R>(&self, f: impl FnOnce(&mut Made) -> R) -> R {
        f(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }

    pub fn get(&self, item: usize) -> Option<Arc<Picture>> {
        self.with(|made| made.pictures.get(item).cloned().flatten())
    }

    /// Of the pictures, wherever they are.
    pub fn bytes(&self) -> usize {
        self.with(|made| made.pictures.iter().flatten().map(|p| p.bytes()).sum())
    }

    pub fn heap_bytes(&self) -> usize {
        self.with(|made| made.pictures.capacity() * size_of::<Option<Arc<Picture>>>())
    }
}

/// What one [`Prepared::make`] did.
#[derive(Clone, Debug, Default)]
pub struct Making {
    /// Where new pictures show, scene px.
    pub shown: Vec<Rect>,
    /// There was no time for all of them.
    pub left: bool,
    /// The shelf did not take one; it is left out.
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
        self.effects.made.with(|made| made.pictures.clear());
    }
}
