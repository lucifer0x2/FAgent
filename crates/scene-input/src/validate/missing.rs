//! Errors about a reference to something the project does not have. Each names the missing
//! ID and offers the closest existing one, or else lists what exists, so a batch can be
//! fixed without another read. `NodeErrorContext::missing` holds the reference as a
//! [`super::reference_keys`] key, for callers that report several failures of one batch.
use super::{scope::Resolver, Lookup};
use crate::{distance_within, error::*, suggest_among, Node, Token};

/// IDs a list shows; the message counts the rest.
const LISTED: usize = 10;
/// Characters of a caller-chosen ID a message echoes: all of one that could exist.
const ECHO: usize = 128;
/// The longest list put in the order of likeness, which compares every ID of it.
const RANKED: usize = 2000;
const CREATE: &str = "create it before its first use";
const IMPORT: &str = "import it first";

/// What a reference names, with the words its error uses.
struct Named<'a> {
    /// The prefix of its `reference_keys` key.
    key: &'a str,
    /// `Token`, `Style`, …
    kind: &'a str,
    /// What could have been meant: `color tokens`, `fonts`, …
    choices: &'a str,
    field: &'a str,
    remedy: &'a str,
}

impl Named<'_> {
    /// `without` are those of `known` that cannot be meant: taking one would be the next error.
    fn missing<'k>(
        &self,
        id: &str,
        known: impl Iterator<Item = &'k str>,
        without: &[&str],
    ) -> StorageError {
        let mut known: Vec<&str> = known.collect();
        let all = known.len();
        known.retain(|k| !without.contains(k));
        let other = if known.len() < all { "other " } else { "" };
        // In one order whatever the store, since the first of two equally close wins.
        known.sort_unstable();
        let near = suggest_among(id, known.iter().copied());
        let shown: String = id.chars().take(ECHO).collect();
        let help = match near {
            Some(near) => format!("did you mean `{near}`?"),
            None if known.is_empty() => format!("the project has no {other}{}", self.choices),
            None => {
                // The closest first: a long list is cut to the likely ones.
                if known.len() <= RANKED && shown.len() == id.len() {
                    let distance = |k: &str| distance_within(&shown, k, usize::MAX);
                    known.sort_by_cached_key(|k| (distance(k), *k));
                }
                let more = match known.len().saturating_sub(LISTED) {
                    0 => String::new(),
                    rest => format!(" and {rest} more"),
                };
                known.truncate(LISTED);
                format!("existing {}: {}{more}", self.choices, known.join(", "))
            }
        };
        let (kind, remedy) = (self.kind, self.remedy);
        let message = format!("{kind} `{shown}` does not exist ({remedy}); {help}");
        let mut error = StorageError::validation(self.field, &message);
        let context = error.node_context();
        context.suggestion = near.map(Into::into);
        context.missing = Some(format!("{}:{id}", self.key));
        error
    }
}

/// A `{tokenId}` whose property takes tokens of type `expected` (`None`: not known here).
pub(super) fn token(lookup: &dyn Lookup, id: &str, expected: Option<&str>) -> StorageError {
    token_at(lookup, id, expected, "tokenId", &[])
}

/// The target of an alias in `token`, of the same type and not itself.
pub(super) fn alias(lookup: &dyn Lookup, id: &str, token: &Token) -> StorageError {
    let expected = Some(token.token_type.as_str());
    token_at(lookup, id, expected, "token.aliasId", &[&token.id])
}

fn token_at(
    lookup: &dyn Lookup,
    id: &str,
    expected: Option<&str>,
    field: &str,
    without: &[&str],
) -> StorageError {
    let choices = expected.map_or("tokens".into(), |kind| format!("{kind} tokens"));
    let known = lookup.tokens();
    let known = known.filter(|t| expected.is_none_or(|kind| t.token_type == kind));
    Named {
        key: "token",
        kind: "Token",
        choices: &choices,
        field,
        remedy: CREATE,
    }
    .missing(id, known.map(|t| t.id.as_str()), without)
}

/// A `styleId`; `kind` is the only style kind its place takes, if there is one.
pub(super) fn style(lookup: &dyn Lookup, id: &str, kind: Option<&str>) -> StorageError {
    let choices = kind.map_or("styles".into(), |kind| format!("{kind} styles"));
    let known = lookup.styles().filter(|s| kind.is_none_or(|k| s.kind == k));
    Named {
        key: "style",
        kind: "Style",
        choices: &choices,
        field: "styleId",
        remedy: CREATE,
    }
    .missing(id, known.map(|s| s.id.as_str()), &[])
}

pub(super) fn font(lookup: &dyn Lookup, id: &str) -> StorageError {
    Named {
        key: "font",
        kind: "Font",
        choices: "fonts",
        field: "fontId",
        remedy: IMPORT,
    }
    .missing(id, lookup.fonts().map(|f| f.id.as_str()), &[])
}

/// A `fontId` that is no string names no font.
pub(super) fn no_font_id() -> StorageError {
    StorageError::validation("fontId", "fontId takes a font ID")
}

/// Assets have no list to choose from: a lookup answers for one ID only.
pub(super) fn asset(id: &str) -> StorageError {
    let shown: String = id.chars().take(ECHO).collect();
    let message = format!("Asset `{shown}` does not exist ({IMPORT}); see list_assets");
    let mut error = StorageError::validation("assetId", &message);
    error.node_context().missing = Some(format!("asset:{id}"));
    error
}

/// An instance's `componentId` that names no component master; `named` is the node it names.
pub(super) fn component(
    lookup: &dyn Lookup,
    id: Option<&str>,
    named: Option<&Node>,
) -> StorageError {
    component_except(lookup, id, named, &[])
}

/// [`component`] for an instance below the nodes `above`: none of them can be its master.
fn component_except(
    lookup: &dyn Lookup,
    id: Option<&str>,
    named: Option<&Node>,
    above: &[&str],
) -> StorageError {
    const FIELD: &str = "props.componentId";
    let Some(id) = id else {
        return StorageError::validation(
            FIELD,
            "An instance needs the ID of a component frame or vector",
        );
    };
    if let Some(node) = named {
        let message = format!(
            "`{id}` is a {} without props.component; an instance needs a component frame or vector",
            node.kind.as_str()
        );
        return StorageError::validation(FIELD, &message);
    }
    Named {
        key: "component",
        kind: "Component",
        choices: "components",
        field: FIELD,
        remedy: CREATE,
    }
    .missing(id, lookup.masters().into_iter(), above)
}

impl Resolver<'_> {
    /// The error for instance `node`, whose `componentId` names no component master.
    pub(super) fn missing_component(&self, node: &Node) -> StorageError {
        let id = node.props["componentId"].as_str();
        let named = id.and_then(|id| self.find(id));
        let parent = node.parent_id.as_deref();
        let above = parent.into_iter().flat_map(|id| self.ancestors(id));
        let above = above.map(|node| node.id.as_str());
        let above: Vec<&str> = parent.into_iter().chain(above).collect();
        component_except(self.lookup, id, named, &above)
    }
}

/// Whether a `reference_keys` key (`token:ink`, `style:body`, `component:card`, `font:…`,
/// `asset:…`) names nothing in `lookup`. Keys with rules of their own (`link:`, `theme:`,
/// `flow:`) are never missing.
pub fn is_missing(lookup: &dyn Lookup, key: &str) -> bool {
    match key.split_once(':') {
        Some(("token", id)) => lookup.token(id).is_none(),
        Some(("style", id)) => lookup.style(id).is_none(),
        Some(("font", id)) => lookup.font(id).is_none(),
        Some(("asset", id)) => lookup.asset(id).is_none(),
        Some(("component", id)) => lookup.node(id).is_none(),
        _ => false,
    }
}

/// The error for a key that [`is_missing`], else `None`. It compares the ID with every one the
/// project has but `without`: the token that is written, or the nodes around the instance.
pub fn missing_reference(lookup: &dyn Lookup, key: &str, without: &[&str]) -> Option<StorageError> {
    let (kind, id) = key.split_once(':').filter(|_| is_missing(lookup, key))?;
    Some(match kind {
        "token" => token_at(lookup, id, None, "tokenId", without),
        "style" => style(lookup, id, None),
        "font" => font(lookup, id),
        "asset" => asset(id),
        _ => component_except(lookup, Some(id), None, without),
    })
}

#[cfg(test)]
#[path = "missing_tests.rs"]
mod tests;
