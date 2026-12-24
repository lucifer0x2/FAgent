//! Covers of the library's cards: which project needs one next, and the textures of those in
//! view. One is made at a time, by the backend (`backend::covers`), and only for cards that
//! are or were in view; `cache` keeps them on disk and `picture` draws them.
use crate::source::ProjectRef;
use egui::{ColorImage, Context, TextureHandle, TextureId, TextureOptions};
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, Instant},
};

pub mod cache;
pub(crate) mod picture;

/// The cover area of a card, in points.
pub const SIZE: [f32; 2] = [340.0, 192.0];
/// Pixels per point of a picture.
pub const SCALE: f32 = 2.0;

/// Cards whose covers are kept ready, the ones seen last first. A texture is about 1 MB.
const KEPT: usize = 36;
/// A card out of view for longer gives its texture back.
const KEEP: Duration = Duration::from_secs(60);
/// An agent commits many times a minute: a cover follows its project at most this often.
const REMAKE: Duration = Duration::from_secs(15);
/// The same while there is nothing to see: a new project gets its first frames soon.
const REMAKE_EMPTY: Duration = Duration::from_secs(3);
/// The same for a project that was too large or too slow to draw.
const REMAKE_SKIPPED: Duration = Duration::from_secs(600);

/// What a card shows of a project at one revision.
#[derive(Debug, Clone, PartialEq)]
pub struct Cover {
    pub revision: u64,
    pub pages: usize,
    /// `None`: the project has no frames, or it was skipped.
    pub picture: Option<Picture>,
    /// The project is too large, or its frames take too long.
    pub skipped: bool,
}

/// Straight (not premultiplied) RGBA8 over the card's ground.
#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// One cover to make.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub project: String,
    pub revision: u64,
    /// The revision of the cover on the card now.
    pub shown: Option<u64>,
}

enum Image {
    None,
    /// Uploaded when the card is next drawn.
    Ready(ColorImage),
    Texture(TextureHandle),
}

struct Entry {
    /// The project's revision in the list.
    revision: u64,
    /// When the card was last in view, and its place there.
    seen: Instant,
    place: usize,
    /// The list revision the backend has answered for.
    answered: Option<u64>,
    /// The last answer was an error; asked again when the list is read again.
    failed: bool,
    /// Revision and page count of the last cover, kept without its texture.
    known: Option<(u64, usize)>,
    image: Image,
    /// Not made again before.
    next_at: Option<Instant>,
}

/// What a card draws.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Shown {
    pub pages: Option<usize>,
    pub picture: Option<TextureId>,
}

#[derive(Default)]
pub struct Covers {
    entries: HashMap<String, Entry>,
    /// The project whose cover the backend is making, and the revision asked for.
    running: Option<(String, u64)>,
}

impl Covers {
    /// The card at `place` is in view: what it shows now. A cover it lacks becomes wanted.
    pub fn show(
        &mut self,
        context: &Context,
        project: &ProjectRef,
        place: usize,
        now: Instant,
    ) -> Shown {
        let entry = self
            .entries
            .entry(project.project_id.clone())
            .or_insert_with(|| Entry {
                revision: project.revision,
                seen: now,
                place,
                answered: None,
                failed: false,
                known: None,
                image: Image::None,
                next_at: None,
            });
        (entry.revision, entry.seen, entry.place) = (project.revision, now, place);
        if let Image::Ready(image) = &mut entry.image {
            let image = std::mem::take(image);
            let name = format!("cover {}", project.project_id);
            let texture = context.load_texture(name, image, TextureOptions::LINEAR);
            entry.image = Image::Texture(texture);
        }
        Shown {
            pages: entry.known.map(|(_, pages)| pages),
            picture: match &entry.image {
                Image::Texture(texture) => Some(texture.id()),
                _ => None,
            },
        }
    }

    /// The next cover to make, unless one is on its way; also releases old textures. Call it
    /// after the cards in view were shown.
    pub fn next(&mut self, now: Instant) -> Option<Request> {
        let kept = self.kept(now);
        for (project, entry) in &mut self.entries {
            if !matches!(entry.image, Image::None) && !kept.contains(project) {
                entry.image = Image::None;
                (entry.answered, entry.next_at) = (None, None);
            }
        }
        if self.running.is_some() {
            return None;
        }
        let project = kept.into_iter().find(|project| {
            let entry = &self.entries[project];
            entry.is_wanted() && entry.next_at.is_none_or(|at| at <= now)
        })?;
        let entry = &self.entries[&project];
        let request = Request {
            revision: entry.revision,
            shown: match entry.image {
                Image::None => None,
                _ => entry.known.map(|(revision, _)| revision),
            },
            project: project.clone(),
        };
        self.running = Some((project, request.revision));
        Some(request)
    }

    /// When [`Covers::next`] has a cover to make that it puts off now.
    pub fn wait(&self, now: Instant) -> Option<Duration> {
        self.entries
            .values()
            .filter(|entry| entry.is_wanted() && now.duration_since(entry.seen) < KEEP)
            .filter_map(|entry| entry.next_at?.checked_duration_since(now))
            .min()
    }

    /// The projects seen last, latest first and then in card order.
    fn kept(&self, now: Instant) -> Vec<String> {
        let mut seen: Vec<_> = self
            .entries
            .iter()
            .filter(|(_, entry)| now.duration_since(entry.seen) < KEEP)
            .map(|(project, entry)| (std::cmp::Reverse(entry.seen), entry.place, project))
            .collect();
        seen.sort_unstable();
        seen.truncate(KEPT);
        seen.into_iter()
            .map(|(_, _, project)| project.clone())
            .collect()
    }

    /// A cover arrived. `last` is false for an older one that is shown until the requested one
    /// is ready; `None` is a failed read.
    pub fn receive(&mut self, project: &str, cover: Option<Cover>, last: bool, now: Instant) {
        let asked = match &self.running {
            Some((running, revision)) if running == project => Some(*revision),
            _ => cover.as_ref().map(|cover| cover.revision),
        };
        if last && self.running.as_ref().is_some_and(|(id, _)| id == project) {
            self.running = None;
        }
        let Some(entry) = self.entries.get_mut(project) else {
            return;
        };
        if last {
            entry.answered = asked;
            entry.failed = cover.is_none();
        }
        let Some(cover) = cover else {
            return;
        };
        if last {
            let pause = match &cover.picture {
                Some(_) => REMAKE,
                None if cover.skipped => REMAKE_SKIPPED,
                None => REMAKE_EMPTY,
            };
            entry.next_at = Some(now + pause);
        }
        entry.known = Some((cover.revision, cover.pages));
        entry.image = cover.picture.map_or(Image::None, |picture| {
            let size = [picture.width as usize, picture.height as usize];
            Image::Ready(ColorImage::from_rgba_unmultiplied(size, &picture.rgba))
        });
    }

    /// A new project list: deleted projects are forgotten and failed covers asked for again.
    pub fn listed(&mut self, projects: &[ProjectRef]) {
        let ids: HashSet<&str> = projects.iter().map(|p| p.project_id.as_str()).collect();
        self.entries.retain(|id, _| ids.contains(id.as_str()));
        for entry in self.entries.values_mut().filter(|entry| entry.failed) {
            (entry.failed, entry.answered) = (false, None);
        }
    }

    /// The library is no longer in front. True when the backend has a cover to stop.
    pub fn stop(&mut self) -> bool {
        self.running.take().is_some()
    }

    /// Another database or server: nothing here belongs to it.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Nothing is on its way and every card in view has its answer.
    pub fn is_settled(&self) -> bool {
        self.running.is_none() && !self.entries.values().any(Entry::is_wanted)
    }
}

impl Entry {
    fn is_wanted(&self) -> bool {
        self.answered != Some(self.revision)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(id: &str, revision: u64) -> ProjectRef {
        ProjectRef {
            project_id: id.into(),
            slug: id.into(),
            name: id.into(),
            revision,
        }
    }

    fn cover(revision: u64, picture: bool) -> Option<Cover> {
        Some(Cover {
            revision,
            pages: 2,
            picture: picture.then(|| Picture {
                width: 1,
                height: 1,
                rgba: vec![9, 9, 9, 255],
            }),
            skipped: false,
        })
    }

    #[test]
    fn covers_are_made_one_at_a_time_for_the_cards_seen_last() {
        let context = Context::default();
        let (mut covers, start) = (Covers::default(), Instant::now());
        for (place, id) in ["above", "a", "b"].into_iter().enumerate() {
            covers.show(&context, &project(id, 1), place, start);
        }
        let now = start + Duration::from_secs(1);
        for (place, id) in [(1, "a"), (2, "b")] {
            covers.show(&context, &project(id, 1), place, now);
        }
        let mut order = Vec::new();
        while let Some(request) = covers.next(now) {
            assert_eq!(covers.next(now), None, "one is on its way");
            covers.receive(&request.project, cover(1, true), true, now);
            order.push(request.project);
        }
        assert_eq!(order, ["a", "b", "above"]);
        assert!(covers.is_settled());
        let shown = covers.show(&context, &project("a", 1), 0, now);
        assert!(shown.picture.is_some() && shown.pages == Some(2));
    }

    #[test]
    fn a_new_revision_keeps_the_old_cover_and_waits_its_turn() {
        let context = Context::default();
        let (mut covers, start) = (Covers::default(), Instant::now());
        covers.show(&context, &project("a", 1), 0, start);
        covers.next(start).unwrap();
        // The list moved on while the cover was made.
        covers.show(&context, &project("a", 2), 0, start);
        covers.receive("a", cover(1, true), true, start);
        assert!(!covers.is_settled());
        assert_eq!(covers.next(start), None, "not twice in a row");
        assert_eq!(covers.wait(start), Some(REMAKE));
        let shown = covers.show(&context, &project("a", 2), 0, start);
        assert!(shown.picture.is_some());
        let request = covers.next(start + REMAKE).unwrap();
        assert_eq!((request.revision, request.shown), (2, Some(1)));
    }

    #[test]
    fn cards_long_out_of_view_release_their_texture_and_get_it_back() {
        let context = Context::default();
        let (mut covers, start) = (Covers::default(), Instant::now());
        for (id, picture) in [("a", true), ("empty", false)] {
            covers.show(&context, &project(id, 1), 0, start);
            covers.next(start).unwrap();
            covers.receive(id, cover(1, picture), true, start);
        }
        let later = start + KEEP;
        assert_eq!(covers.next(later), None, "nobody looks at it");
        let shown = covers.show(&context, &project("a", 1), 0, later);
        assert_eq!((shown.pages, shown.picture), (Some(2), None));
        covers.show(&context, &project("empty", 1), 1, later);
        let request = covers.next(later).unwrap();
        assert_eq!((request.project.as_str(), request.shown), ("a", None));
        covers.receive("a", cover(1, true), true, later);
        assert_eq!(covers.next(later), None, "a project without frames is done");
    }

    #[test]
    fn a_long_list_keeps_a_bounded_number_of_textures() {
        let context = Context::default();
        let (mut covers, now) = (Covers::default(), Instant::now());
        for place in 0..2 * KEPT {
            covers.show(&context, &project(&place.to_string(), 1), place, now);
        }
        let mut made = 0;
        while let Some(request) = covers.next(now) {
            covers.receive(&request.project, cover(1, true), true, now);
            made += 1;
        }
        assert_eq!(made, KEPT);
    }

    #[test]
    fn a_failed_cover_is_asked_for_again_with_the_next_list() {
        let context = Context::default();
        let (mut covers, now) = (Covers::default(), Instant::now());
        covers.show(&context, &project("a", 1), 0, now);
        covers.next(now).unwrap();
        covers.receive("a", None, true, now);
        assert_eq!(covers.next(now), None);
        covers.listed(&[project("a", 1)]);
        assert!(covers.next(now).is_some());
        // The library was left before the answer, which then comes too late.
        assert!(covers.stop() && !covers.stop());
        covers.listed(&[]);
        covers.receive("a", cover(1, true), true, now);
        assert!(covers.next(now).is_none());
    }
}
