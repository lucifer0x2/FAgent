//! What a scene says once for all texts that it is true of, with their number and the first of them:
//! each of them would say the same, and a long list of that hides what is wrong with others.
use crate::model::{AuthoredNode, MeasureRequest, Measurement};
use std::collections::{BTreeMap, BTreeSet};

/// Texts that a note names; it counts them all.
const LISTED: usize = 5;

pub const FONT_FEATURE_MISSING: &str = "FONT_FEATURE_MISSING";

/// What a note says of a font that lacks a feature, whatever the texts are.
pub fn lacks_feature(font: &str, feature: &str) -> String {
    format!("font={font}: the face has no feature {feature}; it changes nothing")
}

/// The [`FONT_FEATURE_MISSING`] of `texts`, which are at least one.
pub fn missing_feature(font: &str, feature: &str, texts: &[&str]) -> String {
    let (first, lacks) = (texts[0], lacks_feature(font, feature));
    format!(
        "{FONT_FEATURE_MISSING} node={first} {lacks}{}",
        among(texts)
    )
}

/// Nothing for one text: the note names it anyway.
fn among(texts: &[&str]) -> String {
    let first = texts[..texts.len().min(LISTED)].join(", ");
    match texts.len() {
        0 | 1 => String::new(),
        count if count > LISTED => format!(" in {count} texts ({first}, …)"),
        count => format!(" in {count} texts ({first})"),
    }
}

/// Collected over the texts of a scene, in its order.
#[derive(Default)]
pub(crate) struct Notes<'a> {
    not_applied: BTreeSet<&'static str>,
    /// The texts that asked for some of these.
    without: Vec<&'a str>,
    /// By font and feature.
    missing: BTreeMap<(&'a str, String), Vec<&'a str>>,
}

impl<'a> Notes<'a> {
    /// What `m`, which answers `request`, says about `node`.
    pub fn add(&mut self, node: &'a AuthoredNode, request: &MeasureRequest, m: &Measurement) {
        let not_applied = request.not_applied(m);
        if !not_applied.is_empty() {
            self.without.push(&node.id);
            self.not_applied.extend(not_applied);
        }
        let font = node.props.font_id.as_deref().unwrap_or("font_bundled");
        for feature in &m.missing_features {
            let texts = self.missing.entry((font, feature.clone())).or_default();
            texts.push(&node.id);
        }
    }

    /// `diagnostics` between what the picture lacks, one note at most, and what changes nothing in it,
    /// which is the first to go where a list is cut.
    pub fn around(self, diagnostics: Vec<String>) -> Vec<String> {
        let lacking = self.without.first().map(|first| {
            let settings = Vec::from_iter(self.not_applied).join(", ");
            let texts = among(&self.without);
            format!("TEXT_FEATURES_UNAVAILABLE node={first}: measurer does not apply {settings}{texts}; drawn without")
        });
        let harmless = self.missing.iter();
        let harmless =
            harmless.map(|((font, feature), texts)| missing_feature(font, feature, texts));
        lacking
            .into_iter()
            .chain(diagnostics)
            .chain(harmless)
            .collect()
    }
}
