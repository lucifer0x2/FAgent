use crate::plans::PlanCache;
use crate::{decode, TextError};
use fagent_layout::Tags;
use harfrust::Feature;
use read_fonts::TableProvider;
use sha2::{Digest, Sha256};
use std::sync::Arc;

/// Explicit manifest labels, as with CSS FontFace descriptors. No system family lookup.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Face {
    pub family: String,
    pub weight: u16,
    pub style: String,
}

/// Verified original identity and structurally checked SFNT, shared cheaply by clones.
#[derive(Clone)]
pub struct Font {
    pub(crate) inner: harfrust::Font,
    sfnt: Arc<Vec<u8>>,
    hash: String,
    face: Option<Face>,
    // User-space values for every axis, retained for avar2 inter-axis mapping.
    location: Vec<(harfrust::Tag, f32)>,
    /// Compiled shape plans of this face, shared by clones (`plans.rs`).
    pub(crate) plans: PlanCache,
    /// Of [`Font::typed`], for every run.
    pub(crate) features: Arc<[Feature]>,
}

/// The axes of a font file with their least, default and largest values.
pub fn axes(bytes: &[u8]) -> Result<Vec<(String, [f32; 3])>, TextError> {
    let source: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(decode::decode(bytes)?);
    let font = harfrust::Font::new(source, 0).ok_or(TextError::FontDecode)?;
    let axes = font.axes().iter().map(|axis| {
        let range = [axis.min_value(), axis.default_value(), axis.max_value()];
        (axis.tag().to_string(), range)
    });
    Ok(axes.collect())
}

fn tag(tag: &str) -> Option<harfrust::Tag> {
    harfrust::Tag::new_checked(tag.as_bytes()).ok()
}

impl Font {
    /// Hash ORIGINAL upload bytes before WOFF2 decoding. Accepts only lower-case SHA256.
    pub fn from_bytes(bytes: impl AsRef<[u8]>, expected_hash: &str) -> Result<Self, TextError> {
        if expected_hash.len() != 64
            || !expected_hash
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(TextError::InvalidHash);
        }
        let bytes = bytes.as_ref();
        if bytes.len() > decode::MAX_FONT_BYTES {
            return Err(TextError::FontLimit);
        }
        let hash = format!("{:x}", Sha256::digest(bytes));
        if hash != expected_hash {
            return Err(TextError::HashMismatch);
        }
        let sfnt = Arc::new(decode::decode(bytes)?);
        let source: Arc<dyn AsRef<[u8]> + Send + Sync> = sfnt.clone();
        let inner = harfrust::Font::new(source, 0).ok_or(TextError::FontDecode)?;
        if !inner.charmap().has_unicode() {
            return Err(TextError::FontDecode);
        }
        let location = inner
            .axes()
            .iter()
            .map(|a| (a.tag(), a.default_value()))
            .collect();
        Ok(Self {
            inner,
            sfnt,
            hash,
            face: None,
            location,
            plans: PlanCache::default(),
            features: Arc::default(),
        })
    }

    /// This face with OpenType features and the axes at `variations`, for everything it is asked:
    /// runs, metrics, ink and outlines. What the face does not have changes nothing; an axis stops at
    /// its ends. To be called on a face as bound: axes that are set already stay where they are.
    ///
    /// The plans are shared. A plan knows its features, and its location where lookups depend on
    /// one.
    pub fn typed(&self, features: &Tags<u16>, variations: &Tags<f32>) -> Self {
        let mut font = self.clone();
        let feature = |(tag, value): (&String, &u16)| {
            Some(Feature::new(self::tag(tag)?, u32::from(*value), ..))
        };
        font.features = features.iter().filter_map(feature).collect();
        let set = |location: &mut Vec<(harfrust::Tag, f32)>| {
            let mut changed = false;
            for (tag, value) in location {
                if let Some(own) = variations.get(tag.to_string().as_str()) {
                    changed |= *value != *own;
                    *value = *own;
                }
            }
            changed
        };
        if set(&mut font.location) {
            font.inner = crate::optical::at_location(&self.inner, &font.location);
        }
        font
    }

    /// Of `features`, those that this face does not have. One that is switched off is not missed.
    pub fn lacks_features(&self, features: &Tags<u16>) -> Vec<String> {
        if features.is_empty() {
            return Vec::new();
        }
        let tables = self.inner.tables();
        let gsub = tables
            .gsub()
            .ok()
            .and_then(|table| table.feature_list().ok());
        let gpos = tables
            .gpos()
            .ok()
            .and_then(|table| table.feature_list().ok());
        let lists = [gsub, gpos];
        let has = |wanted: &str| {
            let mut records = lists
                .iter()
                .flatten()
                .flat_map(|list| list.feature_records());
            records.any(|record| record.feature_tag() == wanted)
        };
        let set = features.iter().filter(|(_, value)| **value > 0);
        let missing = set.filter(|(tag, _)| !has(tag));
        missing.map(|(tag, _)| tag.clone()).collect()
    }

    /// Of `variations`, those that this face has no axis for.
    pub fn lacks_axes(&self, variations: &Tags<f32>) -> Vec<String> {
        let has = |tag: &str| self.location.iter().any(|(own, _)| *own == tag);
        let missing = variations.keys().filter(|tag| !has(tag));
        missing.cloned().collect()
    }

    /// Bind the exact manifest descriptors. Like FontFace, labels need not equal font name
    /// table strings; they must match every measurement request exactly. No synthetic face.
    pub fn with_face(
        mut self,
        family: impl Into<String>,
        weight: u16,
        style: impl Into<String>,
    ) -> Result<Self, TextError> {
        let family = family.into();
        let style = style.into();
        if family.is_empty()
            || family.len() > 1024
            || family.chars().any(char::is_control)
            || !(100..=900).contains(&weight)
            || !matches!(style.as_str(), "normal" | "italic")
        {
            return Err(TextError::InvalidFace);
        }
        for (tag, value) in &mut self.location {
            if *tag == harfrust::Tag::new(b"wght") {
                *value = weight as f32;
            }
        }
        self.inner = crate::optical::at_location(&self.inner, &self.location);
        // Plans of the previous instance are not shared with this font's clones.
        self.plans = PlanCache::default();
        self.face = Some(Face {
            family,
            weight,
            style,
        });
        Ok(self)
    }

    pub fn hash(&self) -> &str {
        &self.hash
    }
    pub fn face(&self) -> Option<&Face> {
        self.face.as_ref()
    }
    /// Decompressed, directory-validated single-face SFNT bytes, not the original WOFF2.
    pub fn sfnt_bytes(&self) -> &[u8] {
        &self.sfnt
    }
    /// Shared exact font instance for a reusable `ScalerFont::unhinted(font.clone(), None)`.
    pub fn shaping_font(&self) -> &harfrust::Font {
        &self.inner
    }

    /// Canvas uses automatic optical sizing in CSS px. Use this exact instance for
    /// outlines too: `shaping_font()` has manifest weight but no automatic optical size.
    pub fn shaping_font_at_size(&self, size: f32) -> Result<harfrust::Font, TextError> {
        if !size.is_finite() || !(1.0..=10000.0).contains(&size) {
            return Err(TextError::InvalidRequest);
        }
        Ok(crate::optical::at_size(&self.inner, size, &self.location))
    }
}
