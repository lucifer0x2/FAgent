use super::{
    animations::check_animations,
    links::check_links,
    missing,
    prop_keys::{check_instance_of, check_keys, check_required},
    scope::Resolver,
    stroke::validate_stroke,
    structural::placed,
    values::*,
};
use crate::{error::*, model::*};
use serde_json::Value;
impl Resolver<'_> {
    pub(super) fn properties(&self, n: &Node) -> Result<()> {
        if let Some(authored) = n.props.as_object() {
            check_keys(&n.kind, authored)?;
        }
        if n.kind == NodeKind::Instance {
            let id = n.props["componentId"].as_str();
            let master = id
                .and_then(|id| self.find(id))
                .filter(|n| n.is_component_master())
                .ok_or_else(|| self.missing_component(n))?;
            // It is drawn as its master is, so it stands only where that could.
            if let Some(parent) = n.parent_id.as_ref().and_then(|id| self.find(id)) {
                placed(&n.id, &master.kind, &parent.kind)?;
            }
            check_instance_of(master, n)?;
            let mut root = n.clone();
            root.kind = master.kind.clone();
            root.props = crate::instance_paint::instance_root_props(&master.props, &n.props)
                .ok_or_else(|| StorageError::validation("props", "Properties must be an object"))?;
            return self.properties(&root);
        }
        let props = self.resolve_scoped_props(n)?;
        let p = props.as_object().unwrap();
        check_keys(&n.kind, p)?;
        // Entry shape first: the per-width size checks below read the entries.
        if let Some(list) = p.get("responsive") {
            self.check_responsive_node(n, list)?;
        }
        let root = n.kind == NodeKind::Frame
            && n.props.get("component").is_none()
            && n.parent_id
                .as_ref()
                .and_then(|p| self.find(p))
                .is_some_and(|p| p.kind == NodeKind::Page);
        self.layout_properties(n, p).map_err(|e| match root {
            true => super::root_size::in_root_words(e, p),
            false => e,
        })?;
        let vector = n.kind == NodeKind::Vector;
        // Where an instance puts `n`, its path is that of the master, which is checked by itself.
        let by_instance = || {
            let own = self.lookup.node(&n.id);
            n.id.contains('/') || own.is_some_and(|own| own.kind == NodeKind::Instance)
        };
        // First, since its states take over whatever is wrong with it.
        if let Some(stroke) = p.get("stroke").filter(|_| vector) {
            super::vector::stroke(stroke, "props.stroke")?;
        }
        for (k, v) in p {
            match k.as_str() {
                "name" => {
                    if v.as_str().is_none_or(|s| s.len() > 256) {
                        return Err(StorageError::validation(
                            "name",
                            "Name must be a string up to 256 bytes",
                        ));
                    }
                }
                "x" | "y" => number(v, -100_000., 100_000., k)?,
                "radius" => super::quad::radius(v)?,
                "fontSize" | "lineHeight" => number(v, 1., 10000., k)?,
                "letterSpacing" | "textWrap" | "textAlign" | "textDecoration" | "textTransform"
                | "maxLines" | "textOverflow" | "fontFeatures" | "fontVariations" => {
                    super::text_props::text_property(k, v)?;
                }
                "opacity" => number(v, 0., 1., k)?,
                "fill" if vector => super::vector::fill(v)?,
                "fill" => super::paint::paint(v, &n.kind)?,
                "shadow" => super::shadow::shadow(v)?,
                "exportSettings" => crate::check_export_settings(v, "exportSettings")?,
                "stroke" if vector => {}
                "stroke" => validate_stroke(v)?,
                "path" => super::vector::path(v, !by_instance())?,
                "viewBox" => super::vector::view_box(v, "props.viewBox")?,
                "textPath" => super::text_path::check(v)?,
                "fillRule" => super::vector::fill_rule(v, "props.fillRule")?,
                "links" => check_links(v)?,
                "flowStart" => self.check_flow_start(n, v)?,
                "animations" => check_animations(v)?,
                "states" => self.check_states(&n.kind, v)?,
                "clip" | "visible" => {
                    if !v.is_boolean() {
                        return Err(StorageError::validation(k, "Clip must be a boolean"));
                    }
                }
                "crop" => {
                    let crop = v.as_object().ok_or_else(|| {
                        StorageError::validation("crop", "Crop must be an object")
                    })?;
                    if crop.len() != 4 {
                        return Err(StorageError::validation(
                            "crop",
                            "Crop requires normalized x, y, width and height",
                        ));
                    }
                    for key in ["x", "y", "width", "height"] {
                        number(
                            crop.get(key).unwrap_or(&Value::Null),
                            if key == "width" || key == "height" {
                                0.000001
                            } else {
                                0.
                            },
                            1.,
                            "crop",
                        )?;
                    }
                    if crop["x"].as_f64().unwrap() + crop["width"].as_f64().unwrap() > 1.
                        || crop["y"].as_f64().unwrap() + crop["height"].as_f64().unwrap() > 1.
                    {
                        return Err(StorageError::validation(
                            "crop",
                            "Normalized crop must stay inside the source image",
                        ));
                    }
                }
                "fontId" => {
                    let id = v.as_str().ok_or_else(missing::no_font_id)?;
                    if self.lookup.font(id).is_none() {
                        return Err(missing::font(self.lookup, id));
                    }
                }
                "assetId" => {
                    let id = v.as_str().ok_or_else(|| {
                        StorageError::validation("assetId", "assetId takes an asset ID")
                    })?;
                    if self.lookup.asset(id).is_none() {
                        return Err(missing::asset(id));
                    }
                }
                "fit" => crate::image_fit::check_fit(v)?,
                "text" if v.as_str().is_none_or(|s| s.len() > 64 * 1024) => {
                    return Err(StorageError::validation(
                        k,
                        "Text must be a plain string up to 64 KiB",
                    ));
                }
                _ => {}
            }
        }
        if vector {
            super::vector::stroke_colors(p)?;
        }
        super::text_path::check_text(p)?;
        super::animated_fill::check_animated_fill(p)?;
        check_required(&n.kind, p)?;
        self.check_axes(p)?;
        if n.kind == NodeKind::Image {
            let asset = p
                .get("assetId")
                .and_then(Value::as_str)
                .and_then(|a| self.lookup.asset(a))
                .ok_or_else(|| {
                    StorageError::validation("assetId", "Image requires an existing asset")
                })?;
            if !asset.media_type.starts_with("image/") {
                return Err(StorageError::validation(
                    "assetId",
                    "Image requires an image asset",
                ));
            }
        }
        if root {
            super::root_size::check_root_size(p)?;
        }
        Ok(())
    }
}
