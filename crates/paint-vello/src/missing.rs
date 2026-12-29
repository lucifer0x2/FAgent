//! What a scene needs and does not have yet. In place of a text without its font or an image there
//! is a placeholder, whose label is not where the text or image would be. A paint without its image
//! is one color, in the shape of whatever it paints.
use crate::cull;
use crate::groups::{self, Groups};
use crate::prepared::Prepared;
use crate::resources::Resources;
use fagent_layout::SceneNode;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use vello_common::kurbo::Rect;

/// Whether text or image `n` is drawn as a placeholder.
pub(crate) fn is_missing(n: &SceneNode, resources: &Resources) -> bool {
    let there = |id: &Option<String>, has: &dyn Fn(&str) -> bool| id.as_deref().is_some_and(has);
    match n.kind.as_str() {
        "text" => !there(&n.font_id, &|id| resources.has_font(id)),
        "image" => !there(&n.asset_id, &|id| resources.has_image(id)),
        _ => false,
    }
}

/// The fonts and images that a scene draws.
#[derive(Debug)]
struct Needs {
    fonts: Vec<String>,
    images: Vec<String>,
    /// Some node does not say which, so it is always a placeholder.
    unnamed: bool,
}

impl Needs {
    fn of(nodes: &[SceneNode]) -> Self {
        let (mut fonts, mut images, mut unnamed) = (Vec::new(), Vec::new(), false);
        for n in nodes {
            images.extend(n.paint_assets().map(str::to_owned));
            let (ids, id) = match n.kind.as_str() {
                "text" => (&mut fonts, &n.font_id),
                "image" => (&mut images, &n.asset_id),
                _ => continue,
            };
            unnamed |= id.is_none();
            ids.extend(id.clone());
        }
        for ids in [&mut fonts, &mut images] {
            ids.sort_unstable();
            ids.dedup();
        }
        Self {
            fonts,
            images,
            unnamed,
        }
    }

    /// A number for the ones that are not there; 0 when all are.
    fn missing(&self, resources: &Resources) -> u64 {
        let fonts = self.fonts.iter().map(|id| resources.has_font(id));
        let images = self.images.iter().map(|id| resources.has_image(id));
        let mut hash = u64::from(self.unnamed);
        for (index, there) in fonts.chain(images).enumerate() {
            if !there {
                // FNV-1a.
                hash = (hash ^ (index as u64 + 2)).wrapping_mul(0x0100_0000_01b3);
            }
        }
        hash
    }
}

/// Culling extents with the labels of placeholders.
#[derive(Debug)]
pub(crate) struct Labels {
    /// As `Prepared::extents` and `Prepared::groups` otherwise.
    pub extents: Vec<Rect>,
    pub groups: Groups,
}

/// [`Labels`] of one [`Prepared`], for what was missing last.
#[derive(Debug, Default)]
pub(crate) struct Missing {
    needs: OnceLock<Needs>,
    labels: Mutex<Option<(u64, Arc<Labels>)>>,
}

impl Missing {
    /// A number for what is missing of `nodes`; 0 when nothing is.
    pub fn key(&self, nodes: &[SceneNode], resources: &Resources) -> u64 {
        let needs = self.needs.get_or_init(|| Needs::of(nodes));
        needs.missing(resources)
    }

    /// `None` when nothing is missing. `nodes` is the list `prepared`, which this is a part of, was
    /// built from.
    pub fn labels(
        &self,
        nodes: &[SceneNode],
        prepared: &Prepared,
        resources: &Resources,
    ) -> Option<Arc<Labels>> {
        let key = self.key(nodes, resources);
        let mut labels = self.labels.lock().unwrap_or_else(PoisonError::into_inner);
        if key == 0 {
            *labels = None;
            return None;
        }
        if let Some((known, labels)) = labels.as_ref().filter(|(known, _)| *known == key) {
            debug_assert_eq!(*known, key);
            return Some(labels.clone());
        }
        let missing = |n: &SceneNode| is_missing(n, resources);
        let extents = cull::extents_with_labels(nodes, prepared, missing);
        let groups = groups::build(nodes, &prepared.children, &extents, &prepared.lod);
        let new = Arc::new(Labels { extents, groups });
        *labels = Some((key, new.clone()));
        Some(new)
    }

    pub fn heap_bytes(&self) -> usize {
        let labels = self.labels.lock().unwrap_or_else(PoisonError::into_inner);
        labels.as_ref().map_or(0, |(_, labels)| {
            labels.extents.capacity() * size_of::<Rect>() + labels.groups.heap_bytes()
        })
    }
}

impl Clone for Missing {
    /// Found out again when needed.
    fn clone(&self) -> Self {
        Self::default()
    }
}
