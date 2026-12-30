//! The property resources, rendered from the storage validator's tables so the published keys
//! are exactly the keys a commit accepts. `props.md` holds the properties most designs use;
//! instances, animations and states have their own resource, read only when a design needs one,
//! and so has what is rarer about paints, shadows and effects, shapes, and text.
//! Every key has its row in exactly one of them: a key no other resource claims is in
//! `props.md`.
mod animations;
mod effects;
mod instances;
mod shape;
mod states;
mod typography;

use fagent_storage::PROPS;
use std::{fmt::Write, sync::OnceLock};

const URI: &str = "skill://fagent/props.md";
const NAME: &str = "FAgent node properties by kind";

/// URI, name and text of each property resource, in `resources/list` order.
pub(crate) fn resources() -> impl Iterator<Item = (&'static str, &'static str, &'static str)> {
    static TEXTS: OnceLock<[String; 7]> = OnceLock::new();
    let texts = TEXTS.get_or_init(|| {
        [
            render(),
            effects::render(),
            shape::render(),
            typography::render(),
            instances::render(),
            animations::render(),
            states::render(),
        ]
    });
    [
        (URI, NAME),
        (effects::URI, effects::NAME),
        (shape::URI, shape::NAME),
        (typography::URI, typography::NAME),
        (instances::URI, instances::NAME),
        (animations::URI, animations::NAME),
        (states::URI, states::NAME),
    ]
    .into_iter()
    .zip(texts)
    .map(|((uri, name), text)| (uri, name, text.as_str()))
}

fn code_list(keys: &[&str]) -> String {
    let keys: Vec<String> = keys.iter().map(|key| format!("`{key}`")).collect();
    keys.join(", ")
}

/// The table rows of the catalog keys `wanted` picks, in catalog order.
fn key_table(out: &mut String, wanted: impl Fn(&str) -> bool) {
    out.push_str("| Key | Kinds | Value |\n| --- | --- | --- |\n");
    for spec in PROPS.iter().filter(|spec| wanted(spec.key)) {
        writeln!(
            out,
            "| `{}` | {} | {}{} |",
            spec.key,
            spec.scope.label(),
            if spec.required { "required; " } else { "" },
            spec.value.replace('|', "\\|"),
        )
        .unwrap();
    }
}

/// Whether another resource holds the key's row.
fn elsewhere(key: &str) -> bool {
    [
        effects::KEYS,
        shape::KEYS,
        typography::KEYS,
        instances::KEYS,
        animations::KEYS,
        states::KEYS,
    ]
    .concat()
    .contains(&key)
}

fn render() -> String {
    let mut out = String::from(
        "# FAgent node properties\n\n\
         The only keys `props` accepts, generated from the validator. A wrong key or kind fails \
         with `field: \"props.<key>\"`, that kind's `allowedKeys` and often a `suggestion`.\n\n",
    );
    write!(
        out,
        "In other resources: {} and every key an `instance` node takes in {}; `animations` in {}; \
         `states` in {}; {} in effects.md; {} in {}; {} in {}.\n\n\
         ## Keys\n\n\
         Kinds are the node kinds that accept the key; `all` is every kind but `instance`.\n\n",
        code_list(instances::KEYS),
        instances::URI,
        animations::URI,
        states::URI,
        code_list(effects::KEYS),
        code_list(shape::KEYS),
        shape::URI,
        code_list(typography::KEYS),
        typography::URI
    )
    .unwrap();
    key_table(&mut out, |key| !elsewhere(key));
    out.push_str(
        "\n## Notes\n\n\
         - Text color and a container's background are `fill`.\n\
         - `update_node` replaces a whole value such as `layout`; with `merge:true` props are a JSON merge patch (objects merge, `null` deletes).\n\
         - Text wrapping collapses ASCII spaces and tabs and keeps LF and (narrow) NBSP; leading and trailing spaces of a paragraph are dropped, so indent with parent padding or gap. Long words break at graphemes. `nowrap` can overflow a fixed box.\n\
         - Not supported: `alignSelf`, `space-around`/`space-evenly`. Do not invent keys for them.\n",
    );
    out
}

#[cfg(test)]
mod tests;
