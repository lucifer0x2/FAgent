//! The one table of authored node properties. The validator checks every authored key
//! against it and the server publishes it as `skill://fagent/props.md`, so the
//! documented keys cannot drift from what a commit accepts.
use crate::model::NodeKind;

/// Node kinds that may author a property.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PropScope {
    Any,
    /// Every kind except page: nodes that draw pixels.
    Rendered,
    /// Every kind except page.
    Layer,
    /// Frames only.
    Frame,
    /// Nodes that can be a component master (`is_component_master`).
    Component,
    Themed,
    Container,
    Text,
    Image,
    Instance,
    Vector,
    /// Every kind except vector, which has no corners and nothing to clip.
    NotVector,
    /// Nodes with a painted box: frame, group, rectangle, image.
    Box,
    /// Containers that are drawn: frame, group.
    Holder,
}

impl PropScope {
    pub fn allows(self, kind: &NodeKind) -> bool {
        match self {
            Self::Any => true,
            Self::Instance => *kind == NodeKind::Instance,
            Self::Rendered => *kind != NodeKind::Page,
            Self::Layer => *kind != NodeKind::Page,
            Self::Frame => *kind == NodeKind::Frame,
            Self::Component => matches!(kind, NodeKind::Frame | NodeKind::Vector),
            Self::Themed => matches!(kind, NodeKind::Frame | NodeKind::Instance),
            Self::Container => kind.container(),
            Self::Text => *kind == NodeKind::Text,
            Self::Image => *kind == NodeKind::Image,
            Self::Vector => *kind == NodeKind::Vector,
            Self::NotVector => *kind != NodeKind::Vector,
            Self::Box => !matches!(kind, NodeKind::Page | NodeKind::Text | NodeKind::Vector),
            Self::Holder => matches!(kind, NodeKind::Frame | NodeKind::Group),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Any => "all",
            Self::Instance => "instance",
            Self::Rendered | Self::Layer => "all but page",
            Self::Frame => "frame",
            Self::Component => "frame, vector",
            Self::Themed => "frame, instance",
            Self::Container => "page, frame, group",
            Self::Text => "text",
            Self::Image => "image",
            Self::Vector => "vector",
            Self::NotVector => "all but vector",
            Self::Box => "frame, group, rectangle, image",
            Self::Holder => "frame, group",
        }
    }
    /// The validation message when a key is authored on a kind outside this scope.
    pub fn requirement(self) -> &'static str {
        match self {
            Self::Any => "Property is supported on every node kind",
            Self::Instance => "Only instances support componentId and overrides",
            Self::Rendered => {
                "Pages cannot be exported or animated; put exportSettings and animations on a node inside a frame"
            }
            Self::Layer => "Pages cannot carry a stroke, shadow, links, states or responsive; put them on a node inside a frame",
            Self::Frame => "Only frames support flowStart and slot",
            Self::Component => "Only a frame or a vector can be a component",
            Self::Themed => "Only frames and instances support a scoped theme",
            Self::Container => "Only containers support layout",
            Self::Text => "Text properties require a text node",
            Self::Image => "Image properties require an image node",
            Self::Vector => "Path properties require a vector node",
            Self::NotVector => "A vector has no corners and clips nothing; put it in a frame for that",
            Self::Box => "Only a frame, group, rectangle or image has a box to paint",
            Self::Holder => "Only a frame or a group is repeated; put the node in a group",
        }
    }
}

/// One authored property: where it may appear, what value it takes, and the names
/// agents commonly try instead (used for "did you mean" suggestions).
#[derive(Debug, Clone, Copy)]
pub struct PropSpec {
    pub key: &'static str,
    pub scope: PropScope,
    /// Required on every node of its scope (text content and metrics, image asset).
    pub required: bool,
    pub value: &'static str,
    pub aliases: &'static [&'static str],
}

const fn prop(
    key: &'static str,
    scope: PropScope,
    required: bool,
    value: &'static str,
    aliases: &'static [&'static str],
) -> PropSpec {
    PropSpec {
        key,
        scope,
        required,
        value,
        aliases,
    }
}

use PropScope::{Any, Container, Frame, Image, Layer, NotVector, Rendered, Text, Vector};

pub const PROPS: &[PropSpec] = &[
    prop("component", PropScope::Component, false, "object {name: string}; reusable master", &[]),
    prop("componentId", PropScope::Instance, true, "ID of a component", &[]),
    prop("slot", Frame, false, "true marks an empty master frame as a slot", &[]),
    prop("slotId", Layer, false, "slot of the parent instance's master; required on its children", &[]),
    prop("overrides", PropScope::Instance, false, "object keyed by master descendant ID or <nestedInstanceId>/<descendantId>. Keys: see Components and instances", &[]),
    prop("theme", PropScope::Themed, false, "string: default or a theme declared by at least one token", &[]),
    prop("visible", Any, false, "boolean; false hides the node and descendants and takes them out of layout (CSS display:none); the scene root stays laid out", &[]),
    prop("name", Any, false, "string, at most 256 bytes", &["title"]),
    prop("styleId", Any, false, "ID of a fill style (any kind) or a text style (text nodes only); its values apply under the node's own props", &["style", "textStyle", "fillStyle", "textStyleId", "fillStyleId"]),
    prop("x", Any, false, "number -100000..100000, or {\"tokenId\"} of a number token; used by a free parent", &["left"]),
    prop("y", Any, false, "as x", &["top"]),
    prop("width", Any, false, "number 0..100000, \"fill\", \"hug\", a literal decimal percentage \"0%\"..\"100%\", or {\"tokenId\"} of a dimension token; root frames need a number; percentage requires a definite parent width (number or fill/percentage chain to a number); fill inside a hug parent axis is rejected, except on the cross axis of an align:\"stretch\" row/column, where it stretches to the line", &["w"]),
    prop("height", Any, false, "values as width; root frames: number, or hug (row/column layout; content height, not the viewport's); percentage and fill rules as width, on the parent height", &["h"]),
    prop("minWidth", Any, false, "number 0..100000 or dimension token; must not exceed maxWidth", &["min-width"]),
    prop("maxWidth", Any, false, "number 0..100000 or dimension token", &["max-width"]),
    prop("minHeight", Any, false, "as minWidth, against maxHeight", &["min-height"]),
    prop("maxHeight", Any, false, "as maxWidth", &["max-height"]),
    prop("layout", Container, false, "object {mode: \"row\"|\"column\"|\"free\", padding?: number, or 1-4 numbers like CSS [all], [vertical, horizontal], [top, horizontal, bottom] or [top, right, bottom, left] (each may be a dimension token), gap?: number or dimension token, wrap?: boolean (row only, needs a definite width), align?: cross axis \"start\" (default)|\"center\"|\"end\"|\"stretch\" (stretches children whose cross size is unset or \"fill\"), justify?: main axis \"start\" (default)|\"center\"|\"end\"|\"space-between\", breakpoints?: up to 8 {maxWidth, layout} entries}; maxWidth must be a strictly increasing integer 1..100000; first viewport.width <= maxWidth selects a full replacement layout (mode required, no nested breakpoints); align/justify need row or column", &["direction", "flexDirection", "flex", "stack", "autoLayout", "mode", "padding", "gap", "wrap", "alignItems", "justifyContent", "paddingTop", "paddingLeft", "itemSpacing"]),
    prop("responsive", Layer, false, "up to 8 {maxWidth, props}, maxWidth as layout.breakpoints; first viewport.width <= maxWidth patches visible, x, y, width, height, min/max sizes (values as base); not on non-component root frames; component roots: no x/y; [] = none", &["mediaQuery"]),
    prop("text", Text, true, "plain string, at most 64 KiB", &["content", "characters", "value", "string"]),
    prop("fontId", Text, false, "ID of an imported font (list_fonts), or choose fontFamily; one font selector is required; may come from a text style", &["font", "fontName"]),
    prop("fontFamily", Text, false, "exact project font family; choose fontId or fontFamily; default weight400/style normal; may come from text style", &["family", "font-family", "typeface"]),
    prop("fontWeight", Text, false, "integer 100..900 or number token; selects an existing exact face, no synthetic bold", &["weight", "font-weight", "bold"]),
    prop("fontStyle", Text, false, "normal or italic; selects an existing exact face", &["italic", "font-style", "slant"]),
    prop("fontSize", Text, true, "number 1..10000 or dimension token; may come from a text style", &["size", "textSize"]),
    prop("lineHeight", Text, true, "number 1..10000 (pixels) or dimension token; may come from a text style", &["leading", "lineSpacing"]),
    prop("textWrap", Text, false, "wrap (default) or nowrap; LF still forces a line; hug+nowrap is max-content", &["whiteSpace", "wordWrap", "textAutoResize", "singleLine"]),
    prop("letterSpacing", Text, false, "signed pixels -1000..1000 or number token; default0; em must be converted using fontSize", &["tracking", "letter-spacing", "charSpacing", "characterSpacing"]),
    prop("textAlign", Text, false, "left (default), center or right; aligns measured lines in the box", &["textAlignHorizontal", "horizontalAlign", "text-align", "alignText"]),
    prop("textDecoration", Text, false, "none (default), underline or line-through, or {line, style?, thickness?, offset?, color?, skipInk?} (type.md); ink is not skipped by itself", &["decoration", "textDecorationLine", "underline", "strikethrough", "textDecorationStyle", "textDecorationColor", "textUnderlineOffset"]),
    prop("fontFeatures", Text, false, "up to 16 OpenType features, {tag: 0..255}: {\"tnum\":1} digits of equal width, {\"liga\":0} no ligatures, {\"ss01\":1} a stylistic set", &["openTypeFeatures", "fontFeatureSettings", "font-feature-settings", "tabularNums", "fontVariantNumeric", "font-variant-numeric"]),
    prop("fontVariations", Text, false, "up to 8 axes of the font (list_fonts), {axis: number}: {\"wdth\":85}; not wght, ital (fontWeight, fontStyle) or opsz (automatic)", &["fontVariationSettings", "font-variation-settings", "axes", "fontStretch"]),
    prop("textTransform", Text, false, "none (default), uppercase, lowercase or capitalize; preserves authored source text", &["textCase", "case", "text-transform", "uppercase", "capitalize"]),
    prop("maxLines", Text, false, "integer 1..10000; hug height = lines × lineHeight", &["lineClamp", "numberOfLines"]),
    prop("textOverflow", Text, false, "clip (default) or ellipsis; needs maxLines", &["truncate", "ellipsis"]),
    prop("textPath", Text, false, "{path, viewBox?, start?}: the text runs along SVG path data, in px of its box or placed as a vector's; needs a width and a height", &["textOnPath", "curvedText", "startOffset", "alongPath", "arc"]),
    prop("fill", Any, false, "solid hex color, color token {\"tokenId\"}, fill style {\"styleId\"}, a gradient {type:\"linear\",angle?:180,stops:[[0,color],...,[1,color]]}, an image {type:\"image\",assetId,fit?}, or type radial, conic, diamond, noise, pattern, mesh (skill://fagent/effects.md). Boxes and vectors also take a list of up to 8 paints, bottom first ([] none). A vector with no paint is #182230; fill animation needs a solid resting fill", &["color", "textColor", "background", "backgroundColor", "fillColor", "bg", "gradient", "backgroundImage", "fills", "linearGradient", "radialGradient", "conicGradient", "imageFill", "backgroundSize"]),
    prop("opacity", Any, false, "number 0..1 or number token; on a container, fades the subtree as one group (CSS opacity)", &["alpha"]),
    prop("clip", NotVector, false, "boolean; clips children to the node bounds; default true on frames/instances; false shows a child's outside stroke or shadow", &["overflow", "clipsContent", "clipContent"]),
    prop("radius", NotVector, false, "number 0..100000 or dimension token, or 1–4 values with CSS shorthand [top-left,top-right,bottom-right,bottom-left]; each value can be a dimension token; overlapping radii scale together like CSS", &["cornerRadius", "borderRadius", "corner_radius", "rx"]),
    prop("cornerSmoothing", PropScope::Box, false, "number 0..1 or number token; eases the corners of `radius` into the edges (squircle); 0.6 is Figma's iOS preset", &["squircle", "cornerShape", "corner-shape", "smoothCorners", "continuousCorners", "cornerCurve"]),
    prop("stroke", Layer, false, "{color, width?, align?, dash?} or a list (≤4, bottom first; [] none): color a solid hex, color token or fill style, 1–4 solids in CSS shorthand [top,right,bottom,left], or a paint as in fill; width (default 1) 0..100000 or dimension token, or 1–4 values; align \"inside\" (default; layout space like a CSS border, widest in a list), \"center\" or \"outside\" (painted only); dash [on, off] px ([] solid), one width/color. Painted above children. On text one outline of the glyphs (type.md). On a vector one {color, width?, cap?, join?, dash?} in viewBox units; cap round (default), butt, square; join round (default), miter, bevel. Longer dashes, dashOffset, cap on boxes, miterLimit, taper: shape.md", &["border", "borderStyle", "strokeDasharray", "borderColor", "borderWidth", "borderTop", "borderRight", "borderBottom", "borderLeft", "strokes", "strokeWidth", "strokeWeight", "strokeColor", "strokeAlign", "outline", "textStroke"]),
    prop("shadow", Layer, false, "array of 0..8 CSS box-shadow layers {x?:0,y?:0,blur?:0,spread?:0,color,inset?:false,blendMode?,showBehind?}; first layer on top; numbers or tokens, limits in effects.md. On text or a vector up to 4, of its outline; states replace all layers", &["boxShadow", "box-shadow", "shadows", "dropShadow", "innerShadow", "elevation", "textShadow", "text-shadow"]),
    prop("effects", Layer, false, "list of {type, …}, one of each type, [] none", &["filter", "backdropFilter", "backdrop-filter", "blur", "layerBlur", "backdropBlur", "backgroundBlur", "glass"]),
    prop("blendMode", Layer, false, "as CSS `mix-blend-mode`: `normal` to `luminosity`, `plus-lighter`", &["mixBlendMode", "mix-blend-mode", "blend", "blending", "layerBlendMode", "compositing"]),
    prop("mask", Layer, false, "one paint, or \"none\": the layer, shadows too, is seen through its alpha, in its box", &["maskImage", "mask-image", "fade", "alphaMask", "opacityMask"]),
    prop("isMask", Layer, false, "true (by its alpha) or \"luminance\": not drawn; the siblings after it, up to the next mask, are seen through it. For free layouts", &["maskType", "clipPath", "clip-path", "maskLayer", "clippingMask"]),
    prop("rotate", Layer, false, "degrees -360..360 clockwise about the middle of the box, or number token; paint only, like CSS", &["rotation", "angle", "transform", "rotateZ", "orientation", "degrees"]),
    prop("flip", Layer, false, "`x` mirrors left and right, `y` top and bottom, `xy`, `none`; before `rotate`", &["mirror", "scaleX", "scaleY", "flipX", "flipY", "flipHorizontal", "flipVertical"]),
    prop("repeat", PropScope::Holder, false, "paints the node with all in it `count` times", &["copies", "repeatGrid", "clones", "transformModifiers", "radialRepeat", "linearRepeat"]),
    prop("path", Vector, true, "SVG path data, or a list of 1..64 {d, fill?, stroke?, fillRule?, opacity?, op?}, bottom first; a paint left out is the node's, \"none\" draws nothing; op joins them: shape.md", &["d", "paths", "pathData", "svg", "svgPath"]),
    prop("viewBox", Vector, false, "[width, height] or [x, y, width, height]; default [24, 24]; shown whole and centered; unset width/height follow it", &["view_box", "view-box"]),
    prop("fillRule", Vector, false, "nonzero (default) or evenodd", &["fill-rule", "fill_rule", "clipRule", "windingRule"]),
    prop("assetId", Image, true, "ID of an imported image asset (import_asset, list_assets)", &["asset", "src", "image", "imageId", "url"]),
    prop("fit", Image, false, "\"fit\" (stretch to bounds, CSS object-fit: fill), \"contain\" (default, whole image inside) or \"cover\" (fill bounds, crop); the same names appear in resolvedProps and scenes", &["objectFit", "scaleMode", "resize"]),
    prop("adjust", Image, false, "any of {exposure, contrast, saturation, temperature, tint, highlights, shadows}, -1..1; -1 saturation is gray", &["filters", "imageFilters", "adjustments", "brightness", "exposure", "contrast", "saturation", "grayscale"]),
    prop("crop", Image, false, "object {x, y, width, height} normalized 0..1, staying inside the source image", &["cropRect", "sourceRect"]),
    prop("exportSettings", Rendered, false, "array of 0..8 {format?: \"png\" | \"svg\", scale?: 0.01..4 | width?: 1..16384 | height?: 1..16384 (only one; none for svg), suffix?: string, svgIdAttribute?: boolean (svg only)} marking the node as an image asset to export (export_nodes); suffix defaults to \"@<scale>x\" when scale is not 1; [] clears it", &["exports", "export", "exportSetting"]),
    prop("links", Layer, false, "array of {to?, on?: \"click\" (default) | \"hover\", action?: \"navigate\" (default) | \"overlay\" | \"back\" | \"close\"}; to = a root frame ID, required for navigate/overlay, absent for back/close; one link per on; hover needs overlay; [] = none", &["reactions", "interactions", "prototype", "onClick", "href", "link", "navigation"]),
    prop("flowStart", Frame, false, "flow name 1–64 bytes, unique in the project; marks this root frame as the first screen of that flow", &["startingPoint", "flowStartingPoint", "start", "entry", "initialRoute"]),
    prop("animations", Rendered, false, "array of at most 8 {name, on?, triggerNodeId?, duration, delay?, easing?, iterations?, direction?, fillMode?, keyframes}; keyframes animate opacity, translateX/Y, scale, rotate and fill from the authored (resting) props; see Animations below; [] = none", &["animation", "motion", "transitions", "transition", "keyframes"]),
    prop("states", Layer, false, "object of hover|pressed|focus|disabled flat visual overrides: fill, opacity, effects, blendMode, radius, stroke, shadow; boxes also cornerSmoothing; a vector no radius; refs resolve per theme; {} clears variants; no inheritance or layout changes", &[]),
];

pub fn prop_spec(key: &str) -> Option<&'static PropSpec> {
    PROPS.iter().find(|spec| spec.key == key)
}

/// Every key a node of this kind may author, in table order.
pub fn allowed_props(kind: &NodeKind) -> Vec<&'static str> {
    if *kind == NodeKind::Instance {
        return crate::instances::INSTANCE_KEYS.to_vec();
    }
    PROPS
        .iter()
        .filter(|spec| spec.scope.allows(kind))
        .map(|spec| spec.key)
        .collect()
}

/// Keys that must be present (authored or from a style) on a node of this kind.
pub fn required_props(kind: &NodeKind) -> impl Iterator<Item = &'static str> + '_ {
    PROPS
        .iter()
        .filter(move |spec| spec.required && spec.scope.allows(kind))
        .map(|spec| spec.key)
}

pub const NODE_KINDS: [NodeKind; 8] = [
    NodeKind::Page,
    NodeKind::Frame,
    NodeKind::Group,
    NodeKind::Rectangle,
    NodeKind::Text,
    NodeKind::Image,
    NodeKind::Instance,
    NodeKind::Vector,
];

#[cfg(test)]
mod tests {
    #[test]
    fn overrides_entry_points_to_the_generated_key_list() {
        // instances.md renders OVERRIDE_KEYS in "Components and instances" (checked by the
        // server's props_doc tests); repeating them here would cost the doc budget twice.
        let value = super::prop_spec("overrides").unwrap().value;
        assert!(value.contains("Keys: see Components and instances"));
        assert!(!value.contains("textDecoration"));
    }
}
