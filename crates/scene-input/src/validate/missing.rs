//! Errors about a reference to something the project does not have. Each names the missing
//! ID and offers the closest existing one, or else lists what exists, so a batch can be
//! fixed without another read. `NodeErrorContext::missing` holds the reference as a
//! [`super::reference_keys`] key, for callers that report several failures of one batch.
use super::{scope::Resolver, Lookup};
use crate::{edit_distance, error::*, model::NodeKind, suggest_among};

/// IDs a list shows; the message counts the rest.
const LISTED: usize = 10;
/// Characters of a caller-chosen ID a message echoes.
const ECHO: usize = 128;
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
    fn missing<'k>(&self, id: &str, known: impl Iterator<Item = &'k str>) -> StorageError {
        let mut known: Vec<&str> = known.collect();
        // In one order whatever the store, since the first of two equally close wins.
        known.sort_unstable();
        let near = suggest_among(id, known.iter().copied());
        let shown: String = id.chars().take(ECHO).collect();
        let help = match near {
            Some(near) => format!("did you mean `{near}`?"),
            None if known.is_empty() => format!("the project has no {}", self.choices),
            None => {
                // The closest first: a long list is cut to the likely ones.
                known.sort_by_cached_key(|k| (edit_distance(&shown, k), *k));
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
    token_at(lookup, id, expected, "tokenId")
}

/// The target of a token alias, of the aliasing token's type.
pub(super) fn alias(lookup: &dyn Lookup, id: &str, expected: &str) -> StorageError {
    token_at(lookup, id, Some(expected), "token.aliasId")
}

fn token_at(lookup: &dyn Lookup, id: &str, expected: Option<&str>, field: &str) -> StorageError {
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
    .missing(id, known.map(|t| t.id.as_str()))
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
    .missing(id, known.map(|s| s.id.as_str()))
}

pub(super) fn font(lookup: &dyn Lookup, id: &str) -> StorageError {
    Named {
        key: "font",
        kind: "Font",
        choices: "fonts",
        field: "fontId",
        remedy: IMPORT,
    }
    .missing(id, lookup.fonts().map(|f| f.id.as_str()))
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
    named: Option<&crate::Node>,
) -> StorageError {
    const FIELD: &str = "props.componentId";
    let Some(id) = id else {
        return StorageError::validation(FIELD, "An instance needs the ID of a component frame");
    };
    if let Some(node) = named {
        let message = format!(
            "`{id}` is a {} without props.component; an instance needs a component frame",
            node.kind.as_str()
        );
        return StorageError::validation(FIELD, &message);
    }
    let mut masters: Vec<&str> = Vec::new();
    for page in lookup.pages() {
        let nodes = lookup.descendants(&page.id).into_iter();
        masters.extend(nodes.filter(|id| {
            let node = lookup.node(id);
            node.is_some_and(|n| n.kind == NodeKind::Frame && n.props.get("component").is_some())
        }));
    }
    Named {
        key: "component",
        kind: "Component",
        choices: "components",
        field: FIELD,
        remedy: CREATE,
    }
    .missing(id, masters.into_iter())
}

impl Resolver<'_> {
    pub(super) fn missing_component(&self, id: Option<&str>) -> StorageError {
        component(self.lookup, id, id.and_then(|id| self.find(id)))
    }
}

/// The error for a `reference_keys` key (`token:ink`, `style:body`, `component:card`,
/// `font:…`, `asset:…`) that names nothing in `lookup`; `None` for one that exists and for
/// keys with rules of their own (`link:`, `theme:`, `flow:`).
pub fn missing_reference(lookup: &dyn Lookup, key: &str) -> Option<StorageError> {
    let (kind, id) = key.split_once(':')?;
    match kind {
        "token" if lookup.token(id).is_none() => Some(token(lookup, id, None)),
        "style" if lookup.style(id).is_none() => Some(style(lookup, id, None)),
        "font" if lookup.font(id).is_none() => Some(font(lookup, id)),
        "asset" if lookup.asset(id).is_none() => Some(asset(id)),
        "component" if lookup.node(id).is_none() => Some(component(lookup, Some(id), None)),
        _ => None,
    }
}
