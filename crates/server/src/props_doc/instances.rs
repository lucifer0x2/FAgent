//! Minimal component authoring contract, outside the compact tool catalog. The key
//! lists come from the validator's constants, so they match what a commit accepts.
use fagent_storage::instances::OVERRIDE_KEYS;

fn keys(list: &[&str]) -> String {
    let keys: Vec<String> = list.iter().map(|key| format!("`{key}`")).collect();
    keys.join(", ")
}

pub(super) fn section() -> String {
    format!(
        "{INTRO}The `instance` keys listed above, except `componentId`, `overrides` and `slotId`, patch \
         the expanded master root: to change the root's fill, stroke, radius, size or \
         padding, write the key on the instance itself, next to `componentId` \
         (`{{\"componentId\":\"card\",\"fill\":\"#ffffff\",\"layout\":{{\"padding\":8}}}}`); \
         {REST}\n\n\
         `overrides` is an object keyed by authored master descendant IDs, never the master \
         root's own ID. A key `<nestedInstanceId>/<descendantId>` (`btn/label`, deeper paths \
         alike) reaches into an instance nested in the master and wins over that instance's \
         own override. Each value is a partial props object accepting {}, validated for the \
         target's kind against the fully merged value; `layout` merges per key and its \
         `breakpoints` replace the master's list, as `responsive` does (no `x`/`y` in entries); \
         where a master breakpoint or `responsive` entry applies, it wins over the patched \
         base, so patch that list too. \
         Shadow arrays (also a state's) and stroke lists replace; states merge per \
         state and visual property (stroke too). {MORE}",
        keys(OVERRIDE_KEYS)
    )
}

const INTRO: &str = "\n## Components and instances\n\n\
     A reusable master is a `frame` with `component: {name: \"TableRow\"}`. Masters \
     may use fill/hug sizing; a rendered root frame \
     still needs a numeric width. Create an `instance` with `componentId` pointing \
     to the master. It inherits the master's layout and paint. ";

const REST: &str = "`layout`, `states` and `stroke` objects merge.";

const MORE: &str = "Font keys, \
     `x`/`y`, structure and component references cannot be overridden. \
     Expanded nodes inherit master root/child states. \
     `update_node` replaces the complete `overrides` object (`merge:true` patches entries; \
     OCD `@set` always patches: `overrides=null` clears all, `{}` changes nothing).\n\n\
     Theme scopes follow fagent://capabilities `restrictions.theme`; context `resolvedProps` \
     use the node's scope, resource token/style `resolvedValue` the requested fallback theme.\n\n\
     Expanded children have stable IDs `<instanceId>/<masterChildId>` and are read-only: \
     update the instance's `props.overrides` instead (`INSTANCE_CHILD_READONLY`). \
     Nesting is limited to 8 component levels; \
     cycles fail with `INSTANCE_CYCLE`. Deleting a referenced master fails with \
     `COMPONENT_IN_USE`, `count` and up to 20 `instanceIds`. Component subtrees cannot \
     carry links, flow starts or animations.\n\n\
     Slots: `slot: true` marks an empty frame in a master (drawn as its own box). An \
     instance's children fill slots: each names one in `slotId`, keeps its ID and is laid \
     out by it (overrides apply) under parent `<instanceId>/<slotId>` in scenes and \
     expanded reads. Edit them like any node; deleting the instance deletes them. \
     Instances inside masters take no children yet.\n\n\
     `get_design_context` defaults to `instances: \"reference\"`: one definition per \
     referenced master in `components`, instances as references and optional computed \
     child bounds/lines. Choose `instances: \"expand\"` for the full virtual tree. \
     Outline and subtree instances carry `childCount` (virtual nodes); scope a virtual \
     child directly to read it. `find_nodes` accepts \
     `kinds: [\"instance\"]` and searches overridden child text using virtual IDs.\n";
