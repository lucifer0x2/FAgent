//! `skill://fagent/instances.md`: component masters, instances, overrides and slots. The key
//! lists come from the validator's constants, so they match what a commit accepts.
use super::{code_list, key_table};
use fagent_storage::instances::{INSTANCE_KEYS, OVERRIDE_KEYS};

pub(super) const URI: &str = "skill://fagent/instances.md";
pub(super) const NAME: &str = "FAgent components, instances and slots";
pub(super) const KEYS: &[&str] = &["component", "componentId", "slot", "slotId", "overrides"];

pub(super) fn render() -> String {
    let mut out = String::from("# Components and instances\n\n");
    key_table(&mut out, |key| KEYS.contains(&key));
    out.push_str(&format!(
        "\nAn `instance` accepts only {}.\n\nA reusable master is a `frame` with `component: {{name: \"TableRow\"}}`; it may use \
         fill/hug sizing (a rendered root frame still needs a numeric width). An `instance` with \
         its `componentId` inherits layout and paint. Instances of an icon (a `vector` \
         with `component`) take no `layout`, `theme`, `clip`, `radius`, `shadow` or children.\n\n\
         ## Root and overrides\n\n\
         The other `instance` keys patch the master root: to change its fill, size or padding, \
         write the key on the instance itself, next to `componentId`: \
         `{{\"componentId\":\"card\",\"fill\":\"#ffffff\",\"layout\":{{\"padding\":8}}}}`. \
         `layout`, `states` and `stroke` objects merge.\n\n\
         `overrides` is keyed by authored master descendant IDs, never the master root's own ID. \
         `<nestedInstanceId>/<descendantId>` (`btn/label`, deeper paths alike) reaches into a \
         nested instance and wins over that instance's own override. Each value is a partial \
         props object accepting {}, validated for the target's kind after merging. `layout` \
         and a `textDecoration` without `line` merge per key; `breakpoints`, like `responsive`, replace the master's list (no \
         `x`/`y` in entries), and an entry that applies wins over the patched base, so patch \
         that list too. Shadow arrays and stroke lists replace; states merge per state and \
         property. Not overridable: font, size, line height, `x`/`y`, structure, component references.\n\n\
         {REST}",
        code_list(INSTANCE_KEYS),
        code_list(OVERRIDE_KEYS)
    ));
    out
}

const REST: &str =
    "`update_node` replaces the whole `overrides` object (`merge:true` patches entries; \
     OCD `@set` always patches: `overrides=null` clears all, `{}` changes nothing).\n\n\
     Expanded children have stable IDs `<instanceId>/<masterChildId>` and are read-only: \
     edit `props.overrides` (`INSTANCE_CHILD_READONLY`). They inherit master states. At most 8 \
     component levels; cycles fail with `INSTANCE_CYCLE`, deleting a referenced master with \
     `COMPONENT_IN_USE`, `count` and up to 20 `instanceIds`. Component subtrees cannot carry \
     links, flow starts or animations.\n\n\
     ## Slots\n\n\
     `slot: true` marks an empty frame in a master (drawn as its own box). An instance's \
     children fill slots: each names one in `slotId`, keeps its ID and is laid out by it \
     (overrides apply) under parent `<instanceId>/<slotId>` in expanded reads. Edit them like \
     any node; deleting the instance deletes them. Instances inside masters take no children \
     yet.\n\n\
     ## Reading\n\n\
     `get_design_context` returns each referenced master once in `components` and instances as \
     references; `instances:\"expand\"` returns the virtual tree. A virtual child's ID works as \
     `nodeId`. `resolvedProps` use the node's own theme scope; a listed token's `resolvedValue` \
     uses the requested theme.\n";
