use super::{
    animated, compact, diagnostics, index::TreeIndex, instances, navigation, notes, pagination,
    path_data, sanitize_asset, tree_ocd, viewports::Computed, NodeFormat, ReadRequest,
};
use crate::error::{ApiError, Result};
use crate::node_rows;
use fagent_storage::{
    resolved_expanded_nodes, resolved_tokens_for_theme, Node, NodeKind, Snapshot,
};
use serde_json::{json, Value};
use std::collections::HashMap;

pub(super) fn read(
    s: &Snapshot,
    name: &str,
    req: ReadRequest,
    scope: String,
    offset: usize,
    computed: Option<Computed>,
) -> Result<Value> {
    let root = req.node_id.as_ref().or(req.frame_id.as_ref());
    if (name == "get_subtree" && req.node_id.is_none())
        || (name == "get_design_context" && req.frame_id.is_none())
    {
        return Err(ApiError::invalid(
            "A subtree requires nodeId; context requires frameId",
        ));
    }
    if req.node_id.is_some() && req.frame_id.is_some() {
        return Err(ApiError::invalid("Choose one scope ID"));
    }
    let context = name == "get_design_context";
    let rows = context && matches!(req.node_format, Some(NodeFormat::Rows));
    let ocd = context && matches!(req.node_format, Some(NodeFormat::Ocd));
    let expanded = if s.nodes.iter().any(|n| n.kind == NodeKind::Instance) {
        std::borrow::Cow::Owned(fagent_storage::instances::expand(&s.nodes)?)
    } else {
        std::borrow::Cow::Borrowed(s.nodes.as_slice())
    };
    let expanded_index = TreeIndex::new(&expanded);
    let expand = context && req.instances.as_deref() == Some("expand");
    let use_expanded = expand || root.is_some_and(|id| id.contains('/'));
    let index = TreeIndex::new(if use_expanded { &expanded } else { &s.nodes });
    if let Some(id) = root {
        let node = index
            .get(id)
            .ok_or_else(|| ApiError::invalid("Scope node does not exist"))?;
        if name == "get_design_context" && node.kind != NodeKind::Frame {
            return Err(ApiError::invalid("frameId must identify a frame"));
        }
    }
    let theme = req.theme.as_deref().unwrap_or("default");
    let resolved = if context {
        resolved_expanded_nodes(s, theme)?
    } else {
        Vec::new()
    };
    let by_id: HashMap<_, _> = resolved.iter().map(|n| (n.id.as_str(), n)).collect();
    let ordered = index.preorder(root.map(String::as_str));
    let expanded_ordered =
        (context && !use_expanded && matches!(&expanded, std::borrow::Cow::Owned(_)))
            .then(|| expanded_index.preorder(root.map(String::as_str)));
    let full_scope = expanded_ordered.as_deref().unwrap_or(&ordered);
    let compact = (context && (ocd || req.compact == Some(true)))
        .then(|| {
            let masters = instances::definition_nodes(s, &ordered);
            let pages = tree_ocd::pages(&TreeIndex::new(&s.nodes), ordered[0].0, &masters, &req);
            let shown = full_scope.iter().map(|(n, _)| *n).chain(masters);
            let shown: Vec<_> = shown.collect();
            compact::Referenced::collect(
                s,
                shown.iter().copied().chain(pages),
                shown
                    .iter()
                    .filter_map(|n| by_id.get(n.id.as_str()))
                    .filter_map(|n| n.props["effectiveTheme"].as_str())
                    .chain(std::iter::once(theme)),
            )
        })
        .transpose()?;
    // Reference mode pages each needed master definition first, then the nodes that use them.
    let mut entries = if context && !expand && !ocd {
        instances::definitions(
            s,
            &ordered,
            req.depth,
            &by_id,
            compact.is_some(),
            super::states::requested(&req),
            req.properties.as_ref(),
        )
    } else {
        Vec::new()
    };
    // depth filters from the scope root (depth 0); omitted, it lists the whole scope.
    for (node, d) in ordered
        .iter()
        .filter(|(_, d)| !ocd && req.depth.is_none_or(|max| *d <= max))
    {
        let mut value = if name == "get_outline" {
            super::tree_nodes::outline_entry(node, req.properties.as_ref())
        } else {
            let mut authored = (*node).clone();
            if let Some(props) = &req.properties {
                authored
                    .props
                    .as_object_mut()
                    .unwrap()
                    .retain(|k, _| props.contains(k));
            }
            let mut value = json!(authored);
            crate::text_escape::annotate(&mut value);
            if context {
                let mut props = by_id[node.id.as_str()].props.clone();
                value["effectiveTheme"] = props
                    .as_object_mut()
                    .unwrap()
                    .remove("effectiveTheme")
                    .unwrap();
                if super::states::requested(&req) {
                    if let Some(states) = super::states::differing(&props, &node.kind) {
                        value["resolvedStates"] = states;
                    }
                }
                if let Some(filter) = &req.properties {
                    props
                        .as_object_mut()
                        .unwrap()
                        .retain(|k, _| filter.contains(k));
                }
                value["resolvedProps"] =
                    compact::resolved_props(compact.is_some(), &authored.props, props);
                if let Some(computed) = &computed {
                    value["computedBounds"] = json!(computed.bounds.get(&node.id));
                }
            }
            path_data::omit(&mut value, node, req.properties.as_ref());
            value
        };
        if !expand {
            instances::reference(node, &mut value, &expanded_index, computed.as_ref());
        }
        let omitted = index.child_count(&node.id);
        if req.depth == Some(*d) && omitted > 0 {
            value["omittedChildren"] = json!(omitted);
        }
        if rows {
            value = node_rows::pack(value);
        }
        entries.push(("nodes".into(), value));
    }
    if let (true, Some(frame)) = (context, root) {
        entries.extend(notes::entries(
            s,
            &index,
            &expanded_index,
            frame,
            &ordered,
            req.notes,
        ));
    }
    let mut response = json!({"schemaVersion":1,"projectId":s.project_id,"revision":s.revision,"scope":root,"nodes":[],"limits":{"depth":req.depth,"nodes":req.limit.unwrap_or(200),"bytes":req.budget.unwrap_or(65536)}});
    if name == "get_outline" && matches!(req.node_format, Some(NodeFormat::Ocd)) {
        let outline = tree_ocd::Outline {
            req: &req,
            index: &index,
            ordered,
            virtual_nodes: |node: &Node| Ok(instances::virtual_nodes(node, &expanded_index).len()),
        };
        return outline.respond(response, offset, &scope);
    }
    if rows {
        response["nodeFormat"] = json!(node_rows::FORMAT);
        response["nodeColumns"] = json!(node_rows::COLUMNS);
    }
    if context {
        response["theme"] = json!(theme);
        compact::mark(&mut response, compact.as_ref());
        response["viewport"] = json!(req.viewport);
        if ocd {
            tree_ocd::declare(&mut response);
        }
        response["diagnostics"] = diagnostics::for_scope(full_scope);
        let text_diagnostics = crate::text_diagnostics::authored(
            s,
            &resolved,
            root.unwrap(),
            req.budget.unwrap_or(65536),
        );
        // Navigation is frame metadata: on the first page only, absent when the frame has none.
        if let Some(nav) = root
            .filter(|_| offset == 0)
            .and_then(|f| navigation::summary(&index, f))
        {
            response["navigation"] = nav;
        }
        if let Some(computed) = &computed {
            let measured_diagnostics = computed.diagnostics.iter().cloned();
            response["computed"] = computed.metadata.clone();
            response["reflow"] = json!(computed.reflow);
            if computed.reflow == Some(true) {
                response["diagnostics"] = json!([]);
            } else if computed.reflow == Some(false) && response["diagnostics"] == json!([]) {
                response["diagnostics"] = diagnostics::unchanged(full_scope);
            }
            response["diagnostics"]
                .as_array_mut()
                .unwrap()
                .extend(measured_diagnostics);
        }
        response["diagnostics"]
            .as_array_mut()
            .unwrap()
            .extend(text_diagnostics);
        let hidden = diagnostics::hidden_effects(full_scope, |id| by_id.get(id).copied());
        let masks = diagnostics::masks_in_layouts(full_scope);
        response["diagnostics"]
            .as_array_mut()
            .unwrap()
            .extend(hidden.into_iter().chain(masks));
        let tokens = resolved_tokens_for_theme(s, theme)?;
        let value = serde_json::to_value(s)?;
        for field in ["tokens", "styles", "assets", "fonts"] {
            if !ocd {
                response[field] = json!([]);
            }
            for item in compact::kept(&value[field], field, compact.as_ref()) {
                let mut item = sanitize_asset(item.clone());
                if field == "tokens" {
                    item["resolvedValue"] = tokens[item["id"].as_str().unwrap()].clone();
                }
                if field == "styles" {
                    item["resolvedValue"] = resolve_style(&item["value"], &tokens);
                }
                if field == "fonts" {
                    super::tree_resources::without_axes(&mut item);
                }
                entries.push((field.into(), item));
            }
        }
        if let Some(referenced) = compact.as_ref().filter(|_| ocd) {
            entries.retain(tree_ocd::is_item);
            let source = tree_ocd::Source {
                snapshot: s,
                req: &req,
                theme,
                index: &index,
                authored: &TreeIndex::new(&s.nodes),
                expanded: &expanded_index,
                resolved: &by_id,
                computed: computed.as_ref(),
                ordered: &ordered,
                referenced,
            };
            let tokens = |theme: &str| Ok(resolved_tokens_for_theme(s, theme)?);
            return tree_ocd::respond(response, source, tokens, entries, offset, &scope);
        }
        if animated::has_tracks(&ordered) {
            let budget = req.budget.unwrap_or(65536);
            let headroom = pagination::metadata_headroom(
                &response,
                entries.get(offset),
                offset,
                budget,
                &scope,
            )?;
            animated::include(&mut response, &ordered, headroom.min(budget / 4))?;
        }
    }
    pagination::page(
        response,
        entries,
        offset,
        req.limit.unwrap_or(200),
        req.budget.unwrap_or(65536),
        &scope,
    )
}
fn resolve_style(value: &Value, tokens: &std::collections::BTreeMap<String, Value>) -> Value {
    if let Some(id) = value["tokenId"].as_str() {
        return tokens.get(id).cloned().unwrap_or(Value::Null);
    }
    match value {
        Value::Object(fields) => fields
            .iter()
            .map(|(k, v)| (k.clone(), resolve_style(v, tokens)))
            .collect(),
        _ => value.clone(),
    }
}
