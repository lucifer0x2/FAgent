//! Pictures that another thread makes, so that none of them holds up a frame. The thread that draws asks what a
//! view needs ([`Prepared::wanted`]). The other one makes each of those as pixels ([`Prepared::make_wanted`]), and there
//! they wait, beside what is shown, until the first one puts them on its shelf ([`Prepared::take`]).
//!
//! They wait in the version of the scene that they are of. When that is no longer shown they are gone with it, so
//! neither thread has to know what the other one is at.
//!
//! What shows through a glass is made as fine as it is looked at, in steps of 2: from far away a page has the pictures of
//! all its frames in a fraction of the memory and the time. One that is finer than needed stays. A coarser one
//! is shown until a finer one is there.
use super::make::Fine;
use super::{Making, Picture, Room, Shelf, Slot, Try};
use crate::effects::Recipe;
use crate::encode::EncodeOptions;
use crate::prepared::Prepared;
use crate::resources::Resources;
use crate::CpuShelf;
use fagent_layout::SceneNode;
use std::sync::Arc;
use vello_common::kurbo::Affine;
use vello_common::paint::ImageSource;
use vello_common::peniko::ImageAlphaType;

/// A picture to be made.
#[derive(Clone, Copy, Debug)]
pub struct Wanted {
    item: usize,
    like: Try,
    fine: Fine,
}

/// Whether what was tried like `have` need not be tried like `now`.
fn is_enough(have: Option<Try>, now: Try) -> bool {
    // The same number, but for how it was computed.
    have.is_some_and(|(missing, pixels)| missing == now.0 && pixels >= 0.99 * now.1)
}

impl Slot {
    /// Whether nothing better than `now` is to come.
    fn has(&self, now: Try) -> bool {
        let waiting = self.waiting.as_ref().map(|waiting| waiting.0);
        let all = [self.tried, self.begun, waiting];
        all.into_iter().any(|have| is_enough(have, now))
    }
}

impl Prepared {
    /// The pictures that a draw with `seen` needs, with those that show in them before them. There is `room` for
    /// each on the board, and what shows through a glass has `per_px` pixels for one px. `nodes` is the list this was
    /// built from.
    pub fn wanted(
        &self,
        nodes: &[SceneNode],
        resources: &mut Resources,
        seen: (Affine, &EncodeOptions),
        (room, per_px): (Room, f64),
    ) -> Vec<Wanted> {
        let items = &self.effects.items;
        if items.is_empty() {
            return Vec::new();
        }
        let missing = resources.on_cpu(|resources| self.missing.key(nodes, resources));
        let fine = Fine {
            most: room.most(),
            glass: per_px,
        };
        let like = |k: usize| {
            let missing = match items[k].recipe {
                Recipe::Drawn(_) => 0,
                _ => missing,
            };
            (missing, self.pixels(nodes, k, fine))
        };
        let there: Vec<bool> = self.effects.made.with(|made| {
            made.slots.resize_with(items.len(), Slot::default);
            let slots = made.slots.iter().enumerate();
            slots.map(|(k, slot)| slot.has(like(k))).collect()
        });
        let is_there = |k: usize| there[k];
        let mut needed: Vec<bool> = (items.iter().zip(&there))
            .map(|(item, there)| !there && self.is_seen(item, Some(seen)))
            .collect();
        for k in (0..items.len()).rev() {
            if needed[k] {
                self.need(k, &is_there, &mut needed);
            }
        }
        let needed = (0..items.len()).filter(|&k| needed[k]);
        let wanted = needed.map(|item| Wanted {
            item,
            like: like(item),
            fine,
        });
        wanted.collect()
    }

    /// Says that one of them is going to be made, so that nobody wants it any more, even if that panics. False when
    /// it was made meanwhile.
    pub fn begin(&self, wanted: &Wanted) -> bool {
        let Wanted { item, like, .. } = *wanted;
        self.effects.made.with(|made| {
            (made.slots).resize_with(self.effects.items.len(), Slot::default);
            let begins = !made.slots[item].has(like);
            if begins {
                made.slots[item].begun = Some(like);
            }
            begins
        })
    }

    /// Makes one that was begun, as pixels, on whichever thread.
    pub fn make_wanted(&self, nodes: &[SceneNode], resources: &mut Resources, wanted: &Wanted) {
        let Wanted { item, like, fine } = *wanted;
        let picture = resources.on_cpu(|resources| {
            resources.halve(&self.copied_images(nodes));
            let item = &self.effects.items[item];
            self.in_all_sizes(nodes, resources, item, fine, &mut CpuShelf)
        });
        self.effects.made.with(|made| {
            // All may have been dropped meanwhile.
            (made.slots).resize_with(self.effects.items.len(), Slot::default);
            let slot = &mut made.slots[item];
            slot.begun = None;
            slot.waiting = Some((like, picture.ok().flatten().map(Arc::new)));
        });
    }

    /// Puts those that wait on `shelf`. `more` is asked before each one, with its bytes; once it says no, the others
    /// are left for the next call.
    pub fn take(&self, shelf: &mut dyn Shelf, more: &mut dyn FnMut(usize) -> bool) -> Making {
        let mut making = Making::default();
        let id = shelf.id();
        for (k, item) in self.effects.items.iter().enumerate() {
            let waiting = self.effects.made.with(|made| {
                if made.shelf != id {
                    // What is on another shelf cannot be shown.
                    for slot in &mut made.slots {
                        (slot.picture, slot.last, slot.tried) = (None, None, None);
                    }
                    made.shelf = id;
                }
                let slot = made.slots.get_mut(k)?;
                let bytes = |picture: &Arc<Picture>| picture.bytes();
                let bytes = slot.waiting.as_ref()?.1.as_ref().map_or(0, bytes);
                if !more(bytes) {
                    making.left = true;
                    return None;
                }
                slot.waiting.take()
            });
            if making.left {
                break;
            }
            let Some((like, picture)) = waiting else {
                continue;
            };
            let picture = picture.and_then(|picture| {
                let put = picture.put(item.shown_in_another, shelf);
                put.map_err(|error| making.failed = Some(error)).ok()
            });
            let changes = self.effects.made.with(|made| {
                let slot = &mut made.slots[k];
                slot.tried = Some(like);
                let last = slot.last.take();
                let changes = picture.is_some() || last.is_some();
                slot.picture = picture.map(Arc::new).or(slot.picture.take());
                changes
            });
            if changes {
                making.shown.push(item.seen);
            }
        }
        making
    }

    /// Leaves out the finest sizes of the pictures that have much more than what is wanted of them now
    /// ([`Prepared::wanted`]).
    pub fn coarsen(&self, nodes: &[SceneNode], (room, per_px): (Room, f64)) {
        let fine = Fine {
            most: room.most(),
            glass: per_px,
        };
        let wanted: Vec<f64> = (0..self.effects.items.len())
            .map(|k| self.pixels(nodes, k, fine))
            .collect();
        self.effects.made.with(|made| {
            for (slot, wanted) in made.slots.iter_mut().zip(wanted) {
                let (Some((_, pixels)), Some(picture)) = (&mut slot.tried, &mut slot.picture)
                else {
                    continue;
                };
                let Some(picture) = Arc::get_mut(picture) else {
                    continue;
                };
                // Each size has a quarter of the pixels of the one before.
                while picture.levels.len() > 1 && *pixels >= 3.9 * wanted {
                    picture.levels.remove(0);
                    *pixels /= 4.0;
                }
            }
        });
    }
}

impl Picture {
    /// The same on `shelf`, with its pixels if another picture shows it.
    fn put(self: Arc<Self>, keeps: bool, shelf: &mut dyn Shelf) -> Result<Self, String> {
        let (area, extend) = (self.area, self.extend);
        // Nobody else has it, unless it shows in what is being made.
        let levels = match Arc::try_unwrap(self) {
            Ok(own) => own.levels,
            Err(shared) => shared.levels.iter().map(super::Level::copy).collect(),
        };
        let put = levels.into_iter().map(|level| {
            let (width, height) = (level.image.width, level.image.height);
            let ImageSource::Pixmap(pixels) = level.image.source else {
                return Err("A picture without pixels".into());
            };
            let kept = keeps.then(|| super::Image {
                source: ImageSource::Pixmap(pixels.clone()),
                width,
                height,
            });
            let rgba = match Arc::try_unwrap(pixels) {
                Ok(own) => own.take_rgba8(ImageAlphaType::AlphaPremultiplied),
                Err(shared) => shared.data_as_u8_slice().to_vec(),
            };
            let (image, keep) = shelf.put(rgba, width, height)?;
            let has_pixels = matches!(image.source, ImageSource::Pixmap(_));
            Ok(super::Level {
                image,
                pixels: kept.filter(|_| !has_pixels),
                _keep: keep,
            })
        });
        Ok(Self {
            levels: put.collect::<Result<_, String>>()?,
            area,
            extend,
        })
    }
}
