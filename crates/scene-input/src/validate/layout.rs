use super::{breakpoints, layout_rule::validate_layout_rule, scope::Resolver, values::number};
use crate::{error::*, model::*, responsive};
use fagent_layout::percentage;
use serde_json::{Map, Value};
use std::borrow::Cow;
use std::cell::OnceCell;

/// Fill in a hug axis has no size to fill; on the cross axis, stretch says what was meant.
fn fill_in_hug(key: &str, parent: &Value) -> StorageError {
    let mut message = "Fill inside a hug axis is ambiguous and unsupported".to_string();
    let cross = match parent.pointer("/layout/mode").and_then(Value::as_str) {
        Some("column") => "width",
        Some("row") => "height",
        _ => "",
    };
    if key == cross {
        message += &format!("; to size children to the widest one, set the parent's layout.align to \"stretch\" and omit the child's {key} (an instance whose master sets {key} uses {key}=\"fill\")");
    }
    StorageError::validation(key, &message)
}

/// Whether `key` is the cross axis of a stretching stack under every layout rule of
/// `parent` (base and breakpoints): a `fill` child there stretches to the line.
fn stretches_cross(key: &str, parent: &Value) -> bool {
    let mode = if key == "height" { "row" } else { "column" };
    let stretches = |rule: &Value| rule["mode"] == mode && rule["align"] == "stretch";
    let layout = &parent["layout"];
    stretches(layout)
        && layout["breakpoints"]
            .as_array()
            .into_iter()
            .flatten()
            .all(|entry| stretches(&entry["layout"]))
}

/// `props` with its `responsive` entry at `width` applied (`None`: the base props).
fn at_width(props: &Map<String, Value>, width: Option<u32>) -> Cow<'_, Map<String, Value>> {
    match width {
        Some(width) if props.contains_key("responsive") => {
            let mut map = props.clone();
            responsive::patch(&mut map, f64::from(width));
            Cow::Owned(map)
        }
        _ => Cow::Borrowed(props),
    }
}

/// The thresholds of `list` when its entries apply, else none.
fn list(patches: bool, list: &Value) -> impl Iterator<Item = u32> + '_ {
    responsive::thresholds(if patches { list } else { &Value::Null })
}

/// One step of a definite-axis walk: `Some(answer)` stops at this size, `None` continues
/// to the parent (fill and percentages take their size from it).
fn axis_step(size: &Value, positive: bool) -> Option<bool> {
    if let Some(size) = size.as_f64() {
        return Some(!positive || size > 0.);
    }
    let relative = size == "fill"
        || size
            .as_str()
            .and_then(percentage)
            .is_some_and(|v| !positive || v > 0.);
    (!relative).then_some(false)
}

/// A node's ancestors, nearest first, each resolved at most once per node check, and
/// whether its entries apply (never on a page child: a scene root ignores its own list).
/// The walk stops at an authored instance: slot content (Task 59) takes its size context
/// from the slot it is placed in, so the checks that need an ancestor beyond it are
/// `deferred` to the placed pass over the expansion, where the parent is `<inst>/<slot>`.
struct Chain<'a> {
    nodes: Vec<(&'a Node, bool, OnceCell<Value>)>,
    deferred: bool,
}

impl Resolver<'_> {
    /// Whether `node`'s `responsive` entries apply at render: not on a page child, which
    /// is a scene root (root frame, component master or page-level instance).
    fn patches(&self, node: &Node) -> bool {
        let parent = node.parent_id.as_ref().and_then(|id| self.find(id));
        !parent.is_some_and(|parent| parent.kind == NodeKind::Page)
    }

    pub(super) fn layout_properties(&self, n: &Node, p: &Map<String, Value>) -> Result<()> {
        let mut chain = Chain {
            nodes: Vec::new(),
            deferred: false,
        };
        for node in self.ancestors(&n.id) {
            if node.kind == NodeKind::Instance {
                chain.deferred = true;
                break;
            }
            chain
                .nodes
                .push((node, self.patches(node), OnceCell::new()));
        }
        let own = self.patches(n);
        // Layout breakpoints apply on every node (a scene root included): each alternate
        // rule of the node and of its parent is checked in its own interval.
        let rules = p.get("layout").map_or(&Value::Null, |l| &l["breakpoints"]);
        let parent_rules = chain.nodes.first().map_or(&Value::Null, |(node, ..)| {
            &node.props["layout"]["breakpoints"]
        });
        let mut widths: Vec<u32> = list(own, p.get("responsive").unwrap_or(&Value::Null))
            .chain(
                (chain.nodes.iter())
                    .flat_map(|(node, patches, _)| list(*patches, &node.props["responsive"])),
            )
            .chain(responsive::thresholds(rules))
            .chain(responsive::thresholds(parent_rules))
            .collect();
        widths.sort_unstable();
        widths.dedup();
        // The base first, so a base error carries no width; then each entry's interval.
        self.layout_at(n, p, None, &chain)?;
        for width in widths {
            let props = at_width(p, own.then_some(width));
            self.layout_at(n, &props, Some(width), &chain)
                .map_err(|mut e| {
                    e.message = format!("{} at viewport widths up to {width}", e.message);
                    e
                })?;
        }
        Ok(())
    }

    /// Ancestor `index` of `chain` (0 = parent) with its entry at `width` applied.
    fn ancestor<'c>(
        &self,
        chain: &'c Chain,
        index: usize,
        width: Option<u32>,
    ) -> Result<Option<Cow<'c, Value>>> {
        let Some((node, patches, cell)) = chain.nodes.get(index) else {
            return Ok(None);
        };
        let props = match cell.get() {
            Some(props) => props,
            None => {
                let props = self.resolve_scoped_props(node)?;
                cell.get_or_init(|| props)
            }
        };
        Ok(Some(match props.as_object() {
            Some(map) if *patches => match at_width(map, width) {
                Cow::Owned(map) => Cow::Owned(Value::Object(map)),
                Cow::Borrowed(_) => Cow::Borrowed(props),
            },
            _ => Cow::Borrowed(props),
        }))
    }

    fn layout_at(
        &self,
        n: &Node,
        p: &Map<String, Value>,
        width: Option<u32>,
        chain: &Chain,
    ) -> Result<()> {
        for key in ["width", "height"] {
            if let Some(v) = p.get(key) {
                if !matches!(v.as_str(), Some("fill" | "hug")) {
                    if v.as_str().and_then(percentage).is_some() {
                        if !self.definite_axis(None, chain, width, key, false)? {
                            return Err(StorageError::validation(
                                key,
                                "Percentage requires a definite parent axis",
                            ));
                        }
                    } else if v.is_string() {
                        return Err(StorageError::validation(
                            key,
                            "Use fill, hug or a literal decimal percentage from 0% to 100%",
                        ));
                    } else {
                        number(v, 0., 100_000., key)?;
                    }
                }
                // A master frame may stand on a page, where nothing hugs it; an icon never does.
                let master = n.kind == NodeKind::Frame && n.is_component_master();
                if v == "fill" && !master {
                    if let Some(props) = self.ancestor(chain, 0, width)? {
                        let hugs =
                            props.get(key).is_none() || props.get(key).is_some_and(|v| v == "hug");
                        if hugs && !stretches_cross(key, &props) {
                            return Err(fill_in_hug(key, &props));
                        }
                    }
                }
            }
        }
        for key in ["minWidth", "maxWidth", "minHeight", "maxHeight"] {
            if let Some(v) = p.get(key) {
                number(v, 0., 100_000., key)?;
            }
        }
        for axis in ["Width", "Height"] {
            if let (Some(min), Some(max)) = (
                p.get(&format!("min{axis}")).and_then(Value::as_f64),
                p.get(&format!("max{axis}")).and_then(Value::as_f64),
            ) {
                if min > max {
                    return Err(StorageError::validation(
                        "bounds",
                        "Minimum must not exceed maximum",
                    ));
                }
            }
        }
        if let Some(v) = p.get("layout") {
            if !n.kind.container() {
                return Err(StorageError::validation(
                    "layout",
                    "Only containers support layout",
                ));
            }
            let l = v
                .as_object()
                .ok_or_else(|| StorageError::validation("layout", "Layout must be an object"))?;
            for (index, rule) in breakpoints::rules(l)?.into_iter().enumerate() {
                validate_layout_rule(rule, index == 0)?;
            }
            // Only the rule active in this interval: each wrapping alternate needs a
            // definite width where it applies, with that interval's entries applied.
            if breakpoints::at(v, width)["wrap"] == true
                && !self.definite_axis(
                    Some(p.get("width").unwrap_or(&Value::Null)),
                    chain,
                    width,
                    "width",
                    true,
                )?
            {
                return Err(StorageError::validation(
                    "width",
                    "Wrap requires definite positive width",
                ));
            }
        }
        if let Some(parent) = self.ancestor(chain, 0, width)? {
            // The parent's rule active in this interval, as for the node's own wrap.
            if breakpoints::at(&parent["layout"], width)["wrap"] == true
                && p.get("width").is_some_and(|v| v == "fill")
                && p.get("minWidth")
                    .and_then(Value::as_f64)
                    .is_none_or(|v| v <= 0.)
            {
                return Err(StorageError::validation(
                    "minWidth",
                    "A width=fill child of a wrapping row needs a positive minWidth, the width where it wraps to the next line (for example minWidth=240)",
                ));
            }
        }
        Ok(())
    }

    /// Whether `key` is definite: the node's own size (`own`, when the walk starts at the
    /// node; `Null` when unset) or else the ancestors' at `width`, until one decides. A
    /// walk reaching a deferred instance passes; the placed pass decides.
    fn definite_axis(
        &self,
        own: Option<&Value>,
        chain: &Chain,
        width: Option<u32>,
        key: &str,
        positive: bool,
    ) -> Result<bool> {
        if let Some(answer) = own.and_then(|size| axis_step(size, positive)) {
            return Ok(answer);
        }
        for index in 0..chain.nodes.len() {
            let props = self.ancestor(chain, index, width)?.unwrap();
            if let Some(answer) = axis_step(&props[key], positive) {
                return Ok(answer);
            }
        }
        Ok(chain.deferred)
    }
}
