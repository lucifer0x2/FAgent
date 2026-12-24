//! Override targets of one instance: a master descendant ID, or a path through nested
//! instances (`btn/label`: `btn` is an instance inside the master, `label` a descendant of
//! `btn`'s master). Each segment is checked against the authored master it names, so a
//! target that a master edit leaves dangling fails on the next commit of that edit.
//! Note anchors on virtual nodes (`card/title`) use the same path grammar ([`resolves`]).
use super::{scope::Resolver, Lookup};
use crate::{instances::INSTANCE_KEYS, *};

/// Where a path stops resolving: the master root, a segment (by index) that is not a
/// descendant of the master it is read in, or a non-instance segment followed by more.
enum Miss<'a> {
    MasterRoot,
    NotDescendant(usize, &'a Node),
    NotInstance(usize),
}

/// Checks that `target` names a descendant of `master`, segment by segment.
pub(super) fn check_target(
    lookup: &dyn Lookup,
    node: &str,
    target: &str,
    master: &Node,
) -> Result<()> {
    let segments: Vec<&str> = target.split('/').collect();
    walk(lookup, target, master).map_err(|miss| match miss {
        Miss::MasterRoot => master_root_target(node, target),
        Miss::NotDescendant(index, current) => not_descendant(
            lookup,
            node,
            target,
            &segments[..index].join("/"),
            segments[index],
            current,
        ),
        Miss::NotInstance(index) => not_instance(node, target, segments[index]),
    })
}

/// True when `path` names a descendant of `master` (or of the nested masters it walks).
pub(super) fn resolves(lookup: &dyn Lookup, path: &str, master: &Node) -> bool {
    walk(lookup, path, master).is_ok()
}

/// The component master of an instance node, if it is one.
pub(super) fn master_of<'a>(lookup: &'a dyn Lookup, node: &Node) -> Option<&'a Node> {
    Some(node)
        .filter(|n| n.kind == NodeKind::Instance)
        .and_then(|n| n.props["componentId"].as_str())
        .and_then(|id| lookup.node(id))
        .filter(|n| n.kind == NodeKind::Frame && n.props.get("component").is_some())
}

fn walk<'a>(
    lookup: &'a dyn Lookup,
    target: &str,
    master: &'a Node,
) -> std::result::Result<(), Miss<'a>> {
    // Override targets are authored master descendants: walk authored ancestors only.
    let plain = Resolver {
        lookup,
        overlay: None,
        theme: "default",
    };
    let mut segments = target.split('/').enumerate().peekable();
    let mut current = master;
    while let Some((index, segment)) = segments.next() {
        if index == 0 && segment == current.id {
            return Err(Miss::MasterRoot);
        }
        if !plain.ancestors(segment).any(|a| a.id == current.id) {
            return Err(Miss::NotDescendant(index, current));
        }
        if segments.peek().is_none() {
            break;
        }
        current = lookup
            .node(segment)
            .and_then(|n| master_of(lookup, n))
            .ok_or(Miss::NotInstance(index))?;
    }
    Ok(())
}
/// An override keyed by the master root: its props are instance keys, not overrides.
fn master_root_target(node: &str, target: &str) -> StorageError {
    let mut error = StorageError::validation(
        &format!("props.overrides.{target}"),
        &format!(
            "Override targets are master descendants; the master root's properties are set on the instance itself (for example {{\"componentId\":\"{target}\",\"fill\":\"#ffffff\"}}). Instance keys: {}",
            INSTANCE_KEYS.join(", ")
        ),
    );
    let context = error.node_context();
    context.node_id = Some(node.into());
    context.allowed_keys = Some(INSTANCE_KEYS.iter().map(|s| (*s).into()).collect());
    error
}

/// A segment that is not a descendant of the master it is read in, most likely a mistyped
/// descendant ID or instance key; the suggestion keeps the path walked so far.
fn not_descendant(
    lookup: &dyn Lookup,
    node: &str,
    target: &str,
    walked: &str,
    segment: &str,
    master: &Node,
) -> StorageError {
    let mut descendants = lookup.descendants(&master.id);
    descendants.sort_unstable();
    let message = match walked {
        "" => "Override target must be a master descendant".to_owned(),
        _ => format!(
            "Override path segment `{segment}` must be a descendant of master `{}`, which `{walked}` uses",
            master.id
        ),
    };
    let mut error = StorageError::validation(&format!("props.overrides.{target}"), &message);
    let near = match walked {
        "" => crate::suggest_among(
            segment,
            descendants.into_iter().chain(INSTANCE_KEYS.iter().copied()),
        )
        .map(str::to_owned),
        _ => crate::suggest_among(segment, descendants).map(|near| format!("{walked}/{near}")),
    };
    let context = error.node_context();
    context.node_id = Some(node.into());
    context.suggestion = near;
    error
}

/// A path segment followed by more segments must be an instance of a component.
fn not_instance(node: &str, target: &str, segment: &str) -> StorageError {
    let mut error = StorageError::validation(
        &format!("props.overrides.{target}"),
        &format!(
            "Override path segment `{segment}` is not an instance; only a nested instance's ID may be followed by /<descendantId>"
        ),
    );
    error.node_context().node_id = Some(node.into());
    error
}
