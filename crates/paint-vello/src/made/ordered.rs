//! Pictures that another thread makes, so that none of them holds up a frame. The thread that draws asks what a
//! view needs ([`Prepared::wanted`]). The other one makes each of those as pixels ([`Prepared::make_wanted`]), and there
//! they wait, beside what is shown, until the first one puts them on its shelf ([`Prepared::take`]).
//!
//! They wait in the version of the scene that they are of. When that is no longer shown they are gone with it, so
//! neither thread has to know what the other one is at.
//!
//! What shows through a glass is made as fine as it is looked at, in steps of 2: from far away a page has the pictures of
//! all its frames in a fraction of the memory and the time. One that is finer than needed stays. A coarser one
//! is shown until a finer one is there. A glass in a picture that has the same pixels at every zoom is as fine as that
//! ([`Item::follows_zoom`]).
//!
//! A picture shows others, so it must not be made while one of them is missing: it would count as done without it.
//! What waits therefore stays where it is found until it is on the shelf, and what was ordered before some were
//! dropped is not made.
//!
//! [`Item::follows_zoom`]: crate::effects::Item::follows_zoom
use super::make::Fine;
use super::room::FINEST;
use super::{Making, Picture, Room, Shelf, Slot, Try};
use crate::effects::{Item, Recipe};
use crate::encode::EncodeOptions;
use crate::prepared::Prepared;
use crate::resources::Resources;
use crate::CpuShelf;
use fagent_layout::SceneNode;
use std::sync::Arc;
use vello_common::kurbo::Affine;
use vello_common::paint::ImageSource;

/// A picture to be made.
#[derive(Clone, Copy, Debug)]
pub struct Wanted {
    item: usize,
    like: Try,
    fine: Fine,
    /// [`super::Made::drops`] when it was ordered.
    drops: u64,
}

impl Try {
    /// Whether what was tried like this need not be tried like `now`.
    fn is_enough(&self, now: &Self) -> bool {
        // The same number, but for how it was computed.
        let reaches = |have: f64, now: f64| have >= 0.99 * now;
        self.missing == now.missing
            && reaches(self.pixels, now.pixels)
            && reaches(self.within, now.within)
    }
}

impl Slot {
    /// Whether nothing better than `now` is to come.
    fn has(&self, now: &Try) -> bool {
        let waiting = self.waiting.as_ref().map(|waiting| waiting.0);
        let mut all = [self.tried, self.begun, waiting].into_iter().flatten();
        all.any(|have| have.is_enough(now))
    }
}

impl Item {
    /// What of `fine` goes for its picture.
    fn fine(&self, fine: Fine) -> Fine {
        let glass = if self.follows_zoom {
            fine.glass
        } else {
            FINEST
        };
        Fine { glass, ..fine }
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
        let like = |k: usize| Try {
            missing: match items[k].recipe {
                Recipe::Drawn(_) => 0,
                _ => missing,
            },
            pixels: self.pixels(nodes, k, fine),
            within: if items[k].shows_follower {
                per_px
            } else {
                FINEST
            },
        };
        let (there, drops): (Vec<bool>, u64) = self.effects.made.with(|made| {
            made.slots.resize_with(items.len(), Slot::default);
            let slots = made.slots.iter().enumerate();
            let there = slots.map(|(k, slot)| slot.has(&like(k))).collect();
            (there, made.drops)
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
        let wanted = needed.map(|k| Wanted {
            item: k,
            like: like(k),
            fine: items[k].fine(fine),
            drops,
        });
        wanted.collect()
    }

    /// Whether one that a draw with `seen` needs is there to be taken since the last [`Prepared::take`]. If one is
    /// still being made, [`Prepared::make_wanted`] says in the end that it is awaited. Nobody orders either again, so without this
    /// they would not be seen before the next draw.
    pub fn awaits(&self, seen: (Affine, &EncodeOptions)) -> bool {
        let items = &self.effects.items;
        self.effects.made.with(|made| {
            let slots = made.slots.iter_mut().zip(items);
            let mut is_there = false;
            for (slot, item) in slots.filter(|(s, _)| s.begun.is_some() || s.waiting.is_some()) {
                if self.is_seen(item, Some(seen)) {
                    slot.awaited = slot.begun.is_some();
                    is_there |= slot.waiting.is_some();
                }
            }
            is_there
        })
    }

    /// The most bytes that one of them takes, wherever it is.
    pub fn bytes_wanted(&self, nodes: &[SceneNode], wanted: &Wanted) -> usize {
        self.most_bytes(nodes, wanted.item, wanted.fine)
    }

    /// Says that one of them is going to be made, so that nobody orders it any more. False when it was made
    /// meanwhile, and when something that shows in it is not there: then it has to be ordered again.
    pub fn begin(&self, wanted: &Wanted) -> bool {
        let Wanted { item, like, .. } = *wanted;
        let within = &self.effects.items[item].within;
        self.effects.made.with(|made| {
            let slots = &mut made.slots;
            // Two threads are at it when there is a new GPU.
            let is_late = made.drops != wanted.drops
                || within.iter().any(|&other| slots[other].begun.is_some());
            let begins = !is_late && !slots[item].has(&like);
            if begins {
                slots[item].begun = Some(like);
            }
            begins
        })
    }

    /// Makes one that was begun, as pixels, on whichever thread. True when it is awaited ([`Prepared::awaits`]).
    pub fn make_wanted(
        &self,
        nodes: &[SceneNode],
        resources: &mut Resources,
        wanted: &Wanted,
    ) -> bool {
        let picture = resources.on_cpu(|resources| {
            resources.halve(&self.copied_images(nodes));
            let item = &self.effects.items[wanted.item];
            self.in_all_sizes(nodes, resources, item, wanted.fine, &mut CpuShelf)
        });
        self.end(wanted, picture.ok().flatten())
    }

    /// Says that one that was begun came to nothing, so that nobody orders it again. True when it is awaited.
    pub fn give_up(&self, wanted: &Wanted) -> bool {
        self.end(wanted, None)
    }

    fn end(&self, wanted: &Wanted, picture: Option<Picture>) -> bool {
        self.effects.made.with(|made| {
            if made.drops != wanted.drops {
                // One that shows in it may have been dropped before that was drawn.
                return false;
            }
            let slot = &mut made.slots[wanted.item];
            slot.begun = None;
            slot.waiting = Some((wanted.like, picture.map(Arc::new)));
            std::mem::take(&mut slot.awaited)
        })
    }

    /// Forgets what is on another shelf than that with `id`: it cannot be shown. What waits stays.
    pub fn leave_shelf(&self, id: u64) {
        self.effects.made.with(|made| {
            if made.shelf == id {
                return;
            }
            made.shelf = id;
            let is_empty = made.slots.iter().all(|slot| slot.picture.is_none());
            for slot in &mut made.slots {
                (slot.picture, slot.last, slot.tried) = (None, None, None);
                if !is_empty {
                    slot.begun = None;
                }
            }
            made.drops += u64::from(!is_empty);
        });
    }

    /// Puts those that wait on `shelf`. `more` is asked before each one, with its bytes; once it says no, the others
    /// are left for the next call.
    pub fn take(&self, shelf: &mut dyn Shelf, more: &mut dyn FnMut(usize) -> bool) -> Making {
        let mut making = Making::default();
        self.leave_shelf(shelf.id());
        for (k, item) in self.effects.items.iter().enumerate() {
            let waiting = self
                .effects
                .made
                .with(|made| made.slots.get(k)?.waiting.clone());
            let Some((like, picture)) = waiting else {
                continue;
            };
            if !more(picture.as_ref().map_or(0, |picture| picture.bytes())) {
                making.left = true;
                break;
            }
            let picture = picture.and_then(|picture| {
                let put = picture.put(item.shown_in_another, shelf);
                put.map_err(|error| making.failed = Some(error)).ok()
            });
            let changes = self.effects.made.with(|made| {
                let slot = &mut made.slots[k];
                // Unless a finer one came meanwhile.
                slot.waiting.take_if(|waiting| waiting.0 == like);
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
                let (Some(tried), Some(picture)) = (&mut slot.tried, &mut slot.picture) else {
                    continue;
                };
                let levels = Arc::get_mut(picture).map(|picture| &mut picture.levels);
                let Some(levels) = levels.and_then(Arc::get_mut) else {
                    continue;
                };
                // Each size has a quarter of the pixels of the one before.
                while levels.len() > 1 && tried.pixels / 4.0 >= 0.99 * wanted {
                    levels.remove(0);
                    tried.pixels /= 4.0;
                }
            }
        });
    }
}

impl Picture {
    /// The same on `shelf`, with its pixels if another picture shows it.
    fn put(&self, keeps: bool, shelf: &mut dyn Shelf) -> Result<Self, String> {
        let put = self.levels.iter().map(|level| {
            let (width, height) = (level.image.width, level.image.height);
            let ImageSource::Pixmap(pixels) = &level.image.source else {
                return Err("A picture without pixels".into());
            };
            let (image, keep) = shelf.put(pixels.data_as_u8_slice().into(), width, height)?;
            let has_pixels = matches!(image.source, ImageSource::Pixmap(_));
            let kept = (keeps && !has_pixels).then(|| super::Image {
                source: ImageSource::Pixmap(pixels.clone()),
                width,
                height,
            });
            Ok(super::Level {
                image,
                pixels: kept,
                _keep: keep,
            })
        });
        Ok(Self {
            levels: Arc::new(put.collect::<Result<_, String>>()?),
            area: self.area,
            extend: self.extend,
        })
    }
}
