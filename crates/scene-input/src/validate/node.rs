use super::{scope::Resolver, values::*};
use crate::{error::*, model::*};
use std::collections::BTreeSet;
impl Resolver<'_> {
    pub(super) fn style(&self, style: &Style) -> Result<()> {
        id(&style.id)?;
        if style.name.len() > 256 {
            return Err(StorageError::validation("name", "Name exceeds 256 bytes"));
        }
        match style.kind.as_str() {
            "fill" => {
                if style.value.get("styleId").is_some() {
                    return Err(StorageError::validation(
                        "style.value",
                        "Style aliases are not supported",
                    ));
                }
                if style.value["type"] == "solid" {
                    super::paint::no_alias(&style.value["color"])?;
                }
                let entries = style.value.as_array().into_iter().flatten();
                if entries.clone().any(|paint| paint.get("styleId").is_some()) {
                    return Err(StorageError::validation(
                        "style.value",
                        "A list in a fill style takes paints and tokens, no other styles",
                    ));
                }
                let fill = self.resolve_fill(&style.value, "fill")?;
                super::paint::check_fill(&fill, "fill", &NodeKind::Rectangle)?;
            }
            "text" => {
                let o = style.value.as_object().ok_or_else(|| {
                    StorageError::validation("value", "Text style must be a property object")
                })?;
                for (k, v) in o {
                    match k.as_str() {
                        "fontId" => {
                            let id = v.as_str().ok_or_else(super::missing::no_font_id)?;
                            if self.lookup.font(id).is_none() {
                                return Err(super::missing::font(self.lookup, id));
                            }
                        }
                        "fill" => {
                            if v.get("styleId").is_some() {
                                return Err(StorageError::validation(
                                    "style.value",
                                    "Style aliases are not supported",
                                ));
                            }
                            super::paint::check_paint(&self.resolve_paint(v, "fill")?, "fill")?;
                        }
                        "fontSize" | "lineHeight" => {
                            number(&self.resolve_value(v, "dimension")?, 1., 10000., k)?;
                        }
                        "letterSpacing" => {
                            super::text_props::text_property(k, &self.resolve_value(v, "number")?)?;
                        }
                        "textWrap" | "textAlign" | "textTransform" => {
                            super::text_props::text_property(k, v)?;
                        }
                        "textDecoration" | "fontFeatures" | "fontVariations" => {
                            if v["color"].get("styleId").is_some() {
                                return Err(StorageError::validation(
                                    "style.value",
                                    "Style aliases are not supported",
                                ));
                            }
                            let mut resolved = v.clone();
                            self.resolve_text_look(k, &mut resolved)?;
                            super::text_props::text_property(k, &resolved)?;
                        }
                        "fontFamily" | "fontWeight" | "fontStyle" => {
                            let resolved = if k == "fontWeight" {
                                self.resolve_value(v, "number")?
                            } else {
                                v.clone()
                            };
                            super::font_face::check_face_property(k, &resolved)?;
                        }
                        _ => {
                            return Err(StorageError::validation(
                                "style.value",
                                "Unsupported text style property",
                            ))
                        }
                    }
                }
                if o.contains_key("fontId") && o.contains_key("fontFamily") {
                    return Err(StorageError::validation(
                        "style.value",
                        "Choose fontId or fontFamily, not both",
                    ));
                }
            }
            _ => {
                return Err(StorageError::validation(
                    "style.kind",
                    "Only primitive fill and text styles are supported",
                ))
            }
        }
        Ok(())
    }
    pub(super) fn node(&self, n: &Node) -> Result<()> {
        id(&n.id)?;
        match (&n.kind, &n.parent_id) {
            (NodeKind::Page, None) => {}
            (NodeKind::Page, Some(_)) => {
                return Err(StorageError::validation("parentId", "Pages must be roots"))
            }
            (_, None) => {
                return Err(StorageError::validation(
                    "parentId",
                    "Non-page nodes require a parent",
                ))
            }
            (_, Some(p)) => {
                let parent = self
                    .find(p)
                    .ok_or_else(|| super::structural::missing_parent(&n.id, p))?;
                if !parent.kind.accepts_children() {
                    let kind = parent.kind.as_str();
                    return Err(super::structural::not_container(&n.id, p, kind));
                }
                super::structural::placed(&n.id, &n.kind, &parent.kind)?;
                let mut ancestors = BTreeSet::new();
                let mut cursor = Some(n.id.as_str());
                while let Some(k) = cursor {
                    if !ancestors.insert(k) {
                        return Err(super::structural::cycle(&n.id, p));
                    }
                    if ancestors.len() > 128 {
                        return Err(StorageError::validation(
                            "parentId",
                            "Tree exceeds maximum depth 128",
                        ));
                    }
                    cursor = self.find(k).and_then(|n| n.parent_id.as_deref());
                }
            }
        }
        self.properties(n)
            .map_err(|e| e.on_node(&n.id, n.kind.as_str()))?;
        Ok(())
    }
}
