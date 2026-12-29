//! The attributes of an element, and what a shape inherits from the groups around it.
use super::super::{paint, shapes, Color, Ink};
use super::limits::{line, Tag};
use fagent_vector::kurbo::Affine;
use roxmltree::Node;

pub(super) const UNSUPPORTED: &str =
    "is not supported: a vector takes shapes with solid colors. Import a PNG instead";

/// `<path> on line 3`.
pub(super) fn place(node: &Node) -> String {
    let (markup, from) = (node.document().input_text(), node.range().start);
    let name = shapes::clipped(Tag::read(&markup[from..]).name);
    format!("<{name}> on line {}", line(markup, from))
}

/// An element with its `style="…"` taken apart.
pub(super) struct Element<'a> {
    pub node: Node<'a, 'a>,
    style: Vec<(&'a str, &'a str)>,
}

/// Properties that change the picture and are left out of it only with one of [`IDLE`]. `clip.rs` has
/// `clip-path`.
const REFUSED: [&str; 8] = [
    "mask",
    "mask-image",
    "filter",
    "marker",
    "marker-start",
    "marker-mid",
    "marker-end",
    "mix-blend-mode",
];
/// The same, but attributes with these names mean something else or nothing.
const REFUSED_IN_STYLE: [&str; 6] = ["d", "translate", "rotate", "scale", "offset", "offset-path"];
/// The same, on the `<svg>` only: nothing else has a background.
const REFUSED_ON_ROOT: [&str; 3] = ["background", "background-color", "background-image"];
const IDLE: [&str; 5] = ["none", "normal", "transparent", "inherit", "initial"];
/// Attributes that show an element only to some, or to nobody. Browsers do not ask them of the `<svg>`.
const CONDITIONS: [&str; 2] = ["requiredExtensions", "systemLanguage"];
/// Browsers take `-webkit-filter` for `filter`, and the same for the others here.
const PREFIX: &str = "-webkit-";

impl<'a> Element<'a> {
    pub fn new(node: Node<'a, 'a>) -> Result<Self, String> {
        let mut element = Self {
            node,
            style: Vec::new(),
        };
        let style = element.attribute("style").unwrap_or_default();
        for declaration in style.split(';').map(str::trim).filter(|d| !d.is_empty()) {
            // Anything but a name before the colon is a comment or a mistake.
            let is_name = |name: &str| {
                let mut bytes = name.bytes();
                bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            };
            match declaration.split_once(':') {
                Some((name, value)) if is_name(name.trim_end()) => {
                    element.style.push((name.trim_end(), value.trim()));
                }
                _ => {
                    let rule = "write name:value pairs with ; between them";
                    return Err(element.invalid("style", declaration, rule));
                }
            }
        }
        Ok(element)
    }

    pub fn attribute(&self, name: &str) -> Option<&'a str> {
        self.node.attribute(name).map(str::trim)
    }

    fn in_style(&self, name: &str) -> Option<&'a str> {
        let is = |property: &str| {
            let (start, rest) = property.split_at_checked(PREFIX.len()).unwrap_or_default();
            let is_prefixed = start.eq_ignore_ascii_case(PREFIX);
            property.eq_ignore_ascii_case(name) || is_prefixed && rest.eq_ignore_ascii_case(name)
        };
        let mut all = self.style.iter().rev();
        all.find(|(property, _)| is(property))
            .map(|(_, value)| *value)
    }

    /// `style` wins over attributes.
    pub fn property(&self, name: &str) -> Option<&'a str> {
        self.in_style(name).or_else(|| self.attribute(name))
    }

    /// A number of a shape: CSS has those of some as properties, the others are attributes only.
    pub fn geometry(&self, name: &str) -> Option<&'a str> {
        match name {
            "x" | "y" | "width" | "height" | "cx" | "cy" | "r" | "rx" | "ry" => self.property(name),
            _ => self.attribute(name),
        }
    }

    /// Its `clip-path`, when it has one.
    pub fn clip_path(&self) -> Option<&'a str> {
        let is = |value: &str, word: &str| value.eq_ignore_ascii_case(word);
        let clip = self.property("clip-path");
        clip.filter(|clip| !is(clip, "none") && !is(clip, "initial"))
    }

    pub fn is_dropped(&self) -> bool {
        let display = self.property("display");
        display.is_some_and(|value| value.eq_ignore_ascii_case("none"))
    }

    pub fn unsupported(&self, what: &str) -> String {
        format!("{what} on {} {UNSUPPORTED}", place(&self.node))
    }

    /// Something that a change of the file avoids: `how` says which.
    pub fn unfit(&self, what: &str, how: &str) -> String {
        format!("{what} on {} is not supported: {how}", place(&self.node))
    }

    /// `value` cannot be read or followed; `rule` says what can.
    pub fn invalid(&self, name: &str, value: &str, rule: &str) -> String {
        self.unfit(&format!("{name}={}", shapes::quoted(value)), rule)
    }

    /// `property` for what is inherited anyway.
    pub fn given(&self, name: &str) -> Option<&'a str> {
        let value = self.property(name);
        value.filter(|value| !value.eq_ignore_ascii_case("inherit"))
    }

    /// `Some(None)` paints nothing.
    fn color(&self, name: &str) -> Result<Option<Option<Color>>, String> {
        let Some(value) = self.given(name) else {
            return Ok(None);
        };
        let wrong = |()| self.unsupported(&format!("{name}={}", shapes::quoted(value)));
        paint::color(value).map(Some).map_err(wrong)
    }

    fn number(&self, name: &str, least: f64) -> Result<Option<f64>, String> {
        let Some(value) = self.given(name) else {
            return Ok(None);
        };
        let number = shapes::length(value).filter(|number| *number >= least);
        let wrong = || self.invalid(name, value, "write a number without a unit");
        number.map(Some).ok_or_else(wrong)
    }

    fn opacity(&self, name: &str) -> Result<Option<f64>, String> {
        let Some(value) = self.given(name) else {
            return Ok(None);
        };
        let (number, whole) = match value.strip_suffix('%') {
            Some(percent) => (percent, 100.0),
            None => (value, 1.0),
        };
        match shapes::numbers(number, "").as_deref() {
            Some(&[number]) => Ok(Some((number / whole).clamp(0.0, 1.0))),
            _ => Err(self.invalid(name, value, "write a number from 0 to 1")),
        }
    }

    fn word(&self, name: &str, words: &[&'static str]) -> Result<Option<&'static str>, String> {
        let Some(value) = self.given(name) else {
            return Ok(None);
        };
        let word = words.iter().find(|word| word.eq_ignore_ascii_case(value));
        let wrong = || self.invalid(name, value, &format!("a vector takes {}", words.join(", ")));
        word.map(|word| Some(*word)).ok_or_else(wrong)
    }

    fn dash(&self) -> Result<Option<Option<[f64; 2]>>, String> {
        let name = "stroke-dasharray";
        let Some(value) = self.given(name) else {
            return Ok(None);
        };
        let wrong = || self.invalid(name, value, "a vector takes two numbers greater than 0");
        dash(value).map(Some).ok_or_else(wrong)
    }

    pub fn transform(&self) -> Result<Affine, String> {
        let Some(value) = self.property("transform") else {
            return Ok(Affine::IDENTITY);
        };
        let by = shapes::transform(value).ok_or_else(|| {
            let rule = "it takes matrix, translate, scale, rotate, skewX and skewY";
            self.invalid("transform", value, rule)
        })?;
        if by == Affine::IDENTITY {
            return Ok(by);
        }
        let origin = self.property("transform-origin");
        let is_zero = |origin: &str| {
            let numbers = shapes::numbers(origin, "px");
            // One number leaves the other half in the middle.
            numbers.is_some_and(|all| all.len() > 1 && all.iter().all(|number| *number == 0.0))
        };
        if !origin.is_none_or(is_zero) {
            let how = "write translate(x y) before the transform and translate(-x -y) after it";
            return Err(self.unfit("transform-origin", how));
        }
        // Others measure the origin from the shape.
        let is_view = |around: &str| {
            ["view-box", "initial"]
                .iter()
                .any(|view| around.eq_ignore_ascii_case(view))
        };
        if !self.in_style("transform-box").is_none_or(is_view) {
            let how = "a transform is in units of the viewBox; remove it";
            return Err(self.unfit("transform-box", how));
        }
        Ok(by)
    }

    /// Refuses what no shape can show, whatever it is on.
    pub fn check(&self) -> Result<(), String> {
        let is_root = self.node.parent_element().is_none();
        let on_root = REFUSED_ON_ROOT.iter().filter(|_| is_root);
        let in_style = on_root.chain(&REFUSED_IN_STYLE);
        let in_style = in_style.map(|name| (name, self.in_style(name)));
        let anywhere = REFUSED.iter().map(|name| (name, self.property(name)));
        let is_active = |value: &str| !IDLE.iter().any(|idle| value.eq_ignore_ascii_case(idle));
        for (name, value) in anywhere.chain(in_style) {
            if value.is_some_and(is_active) {
                return Err(self.unsupported(name));
            }
        }
        let mut conditions = CONDITIONS.iter().filter(|_| !is_root);
        if let Some(name) = conditions.find(|name| self.attribute(name).is_some()) {
            return Err(self.unsupported(name));
        }
        Ok(())
    }
}

/// What a shape takes from itself and the groups around it.
#[derive(Clone)]
pub(super) struct Style<'a> {
    /// What `currentColor` means; [`Color::Current`] unless the file says it.
    color: Option<Color>,
    /// `None` as long as no `fill` is given: that is black, whatever `color` is.
    fill: Option<Option<Color>>,
    stroke: Option<Color>,
    fill_opacity: f64,
    stroke_opacity: f64,
    pub even_odd: bool,
    pub width: f64,
    pub cap: &'static str,
    pub join: &'static str,
    pub miter_limit: f64,
    pub dash: Option<[f64; 2]>,
    pub dash_offset: f64,
    pub stroke_first: bool,
    pub visible: bool,
    /// Something around it, or the element itself, has an opacity of 0.
    pub faded_out: bool,
    /// That of the element alone: `opacity.rs` applies it to what is inside.
    pub opacity: f64,
    /// That of the element alone: `clip.rs` looks at what is inside.
    pub clip: Option<&'a str>,
    /// Not inherited but applied to all that is inside.
    pub transform: Affine,
}

impl Default for Style<'_> {
    fn default() -> Self {
        Self {
            color: Some(Color::Current),
            fill: None,
            stroke: None,
            fill_opacity: 1.0,
            stroke_opacity: 1.0,
            even_odd: false,
            width: 1.0,
            cap: "butt",
            join: "miter",
            miter_limit: shapes::MITER_LIMIT,
            dash: None,
            dash_offset: 0.0,
            stroke_first: false,
            visible: true,
            faded_out: false,
            opacity: 1.0,
            clip: None,
            transform: Affine::IDENTITY,
        }
    }
}

impl<'a> Style<'a> {
    /// That of `element`, inside something with this one.
    pub fn with(&self, element: &Element<'a>) -> Result<Self, String> {
        element.check()?;
        let mut style = self.clone();
        let none = |value: &str| value.eq_ignore_ascii_case("none");
        match element.color("color")? {
            // That around it. `none` is no color, so browsers pass over it.
            None | Some(Some(Color::Current)) => {}
            Some(None) if element.given("color").is_some_and(none) => {}
            Some(color) => style.color = color,
        }
        style.fill = element.color("fill")?.or(style.fill);
        style.stroke = element.color("stroke")?.unwrap_or(style.stroke);
        style.fill_opacity = element
            .opacity("fill-opacity")?
            .unwrap_or(style.fill_opacity);
        style.stroke_opacity = element
            .opacity("stroke-opacity")?
            .unwrap_or(style.stroke_opacity);
        if let Some(rule) = element.word("fill-rule", &["nonzero", "evenodd"])? {
            style.even_odd = rule == "evenodd";
        }
        let visibility = element.word("visibility", &["visible", "hidden", "collapse"])?;
        style.visible = visibility.map_or(style.visible, |visibility| visibility == "visible");

        style.width = element.number("stroke-width", 0.0)?.unwrap_or(style.width);
        let cap = element.word("stroke-linecap", &["butt", "round", "square"])?;
        style.cap = cap.unwrap_or(style.cap);
        let join = element.word("stroke-linejoin", &["miter", "round", "bevel"])?;
        style.join = join.unwrap_or(style.join);
        let miter_limit = element.number("stroke-miterlimit", 1.0)?;
        style.miter_limit = miter_limit.unwrap_or(style.miter_limit);
        style.dash = element.dash()?.unwrap_or(style.dash);
        let dash_offset = element.number("stroke-dashoffset", f64::MIN)?;
        style.dash_offset = dash_offset.unwrap_or(style.dash_offset);
        if let Some(order) = element.given("paint-order") {
            // What is not named follows what is: "stroke" alone puts it under the fill.
            let place = |paint: &str| order.find(paint).unwrap_or(usize::MAX);
            style.stroke_first = place("stroke") < place("fill");
        }

        // Only `inherit` takes that of the element around it, which then counts twice.
        let inherit = |value: &str| value.eq_ignore_ascii_case("inherit");
        if !element.property("opacity").is_some_and(inherit) {
            style.opacity = element.opacity("opacity")?.unwrap_or(1.0);
        }
        style.faded_out |= style.opacity == 0.0;
        style.clip = match element.clip_path() {
            Some(clip) if clip.eq_ignore_ascii_case("inherit") => style.clip,
            clip => clip,
        };
        style.transform *= element.transform()?;
        Ok(style)
    }

    pub fn fill(&self) -> Option<Ink> {
        let color = match &self.fill {
            Some(paint) => self.meant(paint),
            None => Some(Color::Current),
        };
        ink(color, self.fill_opacity)
    }

    pub fn stroke(&self) -> Option<Ink> {
        ink(self.meant(&self.stroke), self.stroke_opacity).filter(|_| self.width > 0.0)
    }

    /// `paint` with what `currentColor` is here.
    fn meant(&self, paint: &Option<Color>) -> Option<Color> {
        match paint {
            Some(Color::Current) => self.color.clone(),
            other => other.clone(),
        }
    }
}

/// `None` when there is nothing to see.
fn ink(color: Option<Color>, opacity: f64) -> Option<Ink> {
    let color = color.filter(|color| match color {
        Color::Literal(hex) => hex.len() != 9 || !hex.ends_with("00"),
        Color::Current => true,
    })?;
    (opacity > 0.0).then_some(Ink { color, opacity })
}

/// Up to two lengths; `Some(None)` for a line without gaps, `None` for a dash that a vector does not
/// have.
fn dash(value: &str) -> Option<Option<[f64; 2]>> {
    if value.eq_ignore_ascii_case("none") {
        return Some(None);
    }
    let [on, off] = match *shapes::numbers(value, "px")?.as_slice() {
        [both] => [both; 2],
        [on, off] => [on, off],
        _ => return None,
    };
    match (on >= 0.0 && off >= 0.0, on, off) {
        (true, _, 0.0) => Some(None),
        // Dots of round or square caps.
        (false, ..) | (_, 0.0, _) => None,
        _ => Some(Some([on, off])),
    }
}
