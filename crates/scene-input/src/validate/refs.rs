use super::{missing, scope::Resolver, values::*, Candidate};
use crate::{error::*, model::*};
use serde_json::{Map, Value};
impl Resolver<'_> {
    pub fn resolve_value(&self, v: &Value, expected: &str) -> Result<Value> {
        if let Some(o) = v.as_object() {
            if o.len() != 1 {
                return Err(StorageError::validation(
                    "ref",
                    "A typed reference must contain exactly one ID",
                ));
            }
            if let Some(t) = o.get("tokenId").and_then(Value::as_str) {
                let token = (self.lookup.token(t))
                    .ok_or_else(|| missing::token(self.lookup, t, Some(expected)))?;
                if token.token_type != expected {
                    let message = format!(
                        "Token type does not match this property, which takes a {expected} token"
                    );
                    return Err(StorageError::validation("tokenId", &message));
                }
                return super::tokens::token_value(self.lookup, &token.id, self.theme);
            }
            if expected == "color" {
                if let Some(s) = o.get("styleId").and_then(Value::as_str) {
                    let style = (self.lookup.style(s))
                        .ok_or_else(|| missing::style(self.lookup, s, Some("fill")))?;
                    if style.kind != "fill" {
                        return Err(StorageError::validation(
                            "styleId",
                            "A fill property requires a fill style",
                        ));
                    }
                    // Defend the resolver itself as well as authored validation:
                    // even a legacy/corrupted style row cannot recurse through
                    // style-to-style aliases or overflow the process stack.
                    if style.value.get("styleId").is_some() {
                        return Err(StorageError::validation(
                            "style.value",
                            "Style aliases are not supported",
                        ));
                    }
                    if style.value.get("type").is_some() {
                        return Err(StorageError::validation(
                            "color",
                            "Color must be a solid color; the fill style is a gradient",
                        ));
                    }
                    return self.resolve_value(&style.value, "color");
                }
            }
            return Err(StorageError::validation(
                "ref",
                "Unsupported reference binding",
            ));
        }
        literal(v, expected)?;
        Ok(v.clone())
    }
    pub(super) fn resolve_props(&self, node: &Node) -> Result<Value> {
        let authored = node
            .props
            .as_object()
            .ok_or_else(|| StorageError::validation("props", "Properties must be an object"))?;
        let mut out = Map::new();
        if let Some(style_id) = authored.get("styleId") {
            let style_id = style_id
                .as_str()
                .ok_or_else(|| StorageError::validation("styleId", "styleId takes a style ID"))?;
            let kind = (node.kind != NodeKind::Text).then_some("fill");
            let style = (self.lookup.style(style_id))
                .ok_or_else(|| missing::style(self.lookup, style_id, kind))?;
            match style.kind.as_str() {
                "text" if node.kind == NodeKind::Text => out.extend(
                    style
                        .value
                        .as_object()
                        .ok_or_else(|| {
                            StorageError::validation("style.value", "Text style must be an object")
                        })?
                        .clone(),
                ),
                "fill" => {
                    out.insert("fill".into(), style.value.clone());
                }
                _ => {
                    return Err(StorageError::validation(
                        "styleId",
                        "Style kind is not supported on this node",
                    ))
                }
            }
        }
        out.extend(authored.clone());
        out.remove("styleId");
        let vector = node.kind == NodeKind::Vector;
        for (k, v) in out.iter_mut() {
            if let Some(expected) = expected_kind(k) {
                if v.is_object() {
                    *v = self.resolve_value(v, expected)?;
                }
            }
            if super::text_look::KEYS.contains(&k.as_str()) {
                self.resolve_text_look(k, v)?;
            }
            if k == "responsive" {
                self.resolve_responsive(v)?;
            }
            if k == "stroke" {
                match vector {
                    true => self.resolve_vector_stroke(v, "props.stroke")?,
                    false => self.resolve_stroke(v)?,
                }
            }
            if k == "path" && vector {
                self.resolve_path(v)?;
            }
            if k == "fill" && !(vector && super::vector::is_none(v)) {
                *v = self.resolve_paint(v)?;
            }
            if k == "radius" {
                self.resolve_quad(v, "dimension", "radius")?;
            }
            if k == "shadow" {
                self.resolve_shadow(v)?;
            }
            if k == "animations" {
                self.resolve_animations(v)?;
            }
            if k == "states" && node.kind != NodeKind::Page {
                self.resolve_states(&node.kind, v)?;
            }
            if k == "layout" {
                self.resolve_layout_refs(v)?;
            }
        }
        if vector {
            super::vector::merge_state_strokes(&mut out);
        }
        if node.kind == NodeKind::Text {
            self.select_font_face(&mut out, authored)?;
        }
        Ok(Value::Object(out))
    }

    /// Token refs inside `responsive` entries resolve like the base keys they replace.
    /// Malformed entries stay as authored for the shape check to name.
    fn resolve_responsive(&self, list: &mut Value) -> Result<()> {
        for (i, entry) in list.as_array_mut().into_iter().flatten().enumerate() {
            let Some(props) = entry.get_mut("props").and_then(Value::as_object_mut) else {
                continue;
            };
            for (key, value) in props.iter_mut() {
                // Other keys fail the shape check, which names them.
                let allowed = crate::responsive::RESPONSIVE_KEYS.contains(&key.as_str());
                if let Some(expected) = expected_kind(key).filter(|_| allowed && value.is_object())
                {
                    *value = self.resolve_value(value, expected).map_err(|mut e| {
                        e.field = Some(format!("props.responsive[{i}].props.{key}"));
                        e
                    })?;
                }
            }
        }
        Ok(())
    }
}

/// The token type a numeric key's `{tokenId}` must have.
fn expected_kind(key: &str) -> Option<&'static str> {
    match key {
        "width" | "height" | "minWidth" | "minHeight" | "maxWidth" | "maxHeight" | "fontSize"
        | "lineHeight" => Some("dimension"),
        "x" | "y" | "opacity" | "fontWeight" | "letterSpacing" => Some("number"),
        _ => None,
    }
}

/// Resolution mirrors `visible:false` as zero opacity; a node with a `responsive` list
/// waits for the scene input boundary, where an entry may change `visible`.
pub(super) fn mirror_hidden(props: &mut Value) {
    if props["visible"] == false && props.get("responsive").is_none() {
        props["opacity"] = serde_json::json!(0);
    }
}
/// Resolve only supported typed refs into primitive renderer properties.
pub fn resolved_nodes(snapshot: &Snapshot) -> Result<Vec<Node>> {
    resolved_nodes_for_theme(snapshot, "default")
}
/// Resolve a concrete design theme; authored snapshot properties stay intact.
pub fn resolved_nodes_for_theme(snapshot: &Snapshot, theme: &str) -> Result<Vec<Node>> {
    resolve_nodes(snapshot, theme, false)
}
/// Compute boundary: references are expanded before style/token resolution.
pub fn resolved_expanded_nodes(snapshot: &Snapshot, theme: &str) -> Result<Vec<Node>> {
    resolve_nodes(snapshot, theme, true)
}
fn resolve_nodes(snapshot: &Snapshot, theme: &str, expanded: bool) -> Result<Vec<Node>> {
    let mut c = Candidate::from_snapshot(snapshot);
    c.validate()?;
    c.select_theme(theme)?;
    let nodes = if expanded {
        crate::instances::expand(&snapshot.nodes)?
    } else {
        snapshot.nodes.clone()
    };
    // Virtual parents must be looked up at their placed IDs, never in master ancestry.
    c.nodes = nodes.iter().cloned().map(|n| (n.id.clone(), n)).collect();
    nodes
        .into_iter()
        .map(|mut n| {
            // `fit` keeps its authored name: resolved props and scenes share IMAGE_FITS.
            let effective_theme = c.effective_theme(&n)?.to_string();
            n.props = c.resolve_props(&n)?;
            if expanded {
                n.props["effectiveTheme"] = Value::String(effective_theme);
            }
            if expanded {
                mirror_hidden(&mut n.props);
            }
            Ok(n)
        })
        .collect()
}

/// Read back literal token values at one concrete theme and snapshot revision.
pub fn resolved_tokens_for_theme(
    snapshot: &Snapshot,
    theme: &str,
) -> Result<std::collections::BTreeMap<String, Value>> {
    let mut c = Candidate::from_snapshot(snapshot);
    c.validate()?;
    c.select_theme(theme)?;
    c.tokens
        .keys()
        .map(|id| Ok((id.clone(), c.token_value(id, theme)?)))
        .collect()
}
