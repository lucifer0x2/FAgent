/// What a client is told on connect: how to author a design, how to implement one in code, and
/// which resource holds the details of each case, which the tool list alone does not make obvious.
///
/// Clients cut this text (one keeps 4,096 characters), so it stays within that and the rules an
/// agent needs in every session come first. Details belong in a skill or a tool description.
pub const CONNECT: &str = "FAgent: versioned design tools over a local design store. Every read \
is one consistent revision. Read the resource of your task with resources/read, or the \
read_guide tool if you have no such call, the others only when their case comes up:
- skill://fagent/author-frame.md, skill://fagent/ocd.md (batch syntax): author or edit a design
- skill://fagent/implement-frame.md: design to code; viewer links
- skill://fagent/props.md, skill://fagent/effects.md: every property; gradients, effects
- skill://fagent/instances.md: masters, instances, overrides, slots
- skill://fagent/animations.md, skill://fagent/states.md: motion; hover, pressed, focus, disabled
- skill://fagent/json-operations.md: JSON instead of OCD
- fagent://capabilities: what PNG, preview or SVG cannot show

Authoring: write with apply_batch (atomic), not with a JS, shell or HTTP client of your own; \
prefer its source input (OCD). Read get_outline or the scoped context before \
editing. Create a page, a frame, then descendants. Default to row/column stacks; keep free for \
overlays and decoration. Reuse tokens, styles and component masters (kind instance, componentId) \
before copying trees. One text node per paragraph or label, with its real copy; it needs a font, \
size and line height, its own or from a text style. A wrong key fails with allowedKeys and a \
suggestion.

Commits: choose node IDs (A-Za-z0-9_-) yourself and one idempotencyKey per batch. Send the \
batch directly: an invalid one commits nothing and leaves its key unused, so fix all it reports (otherErrors too) \
and call again. After a lost response resend the same body and key. After success use \
committedRevision and the result; do not read back what you wrote. dryRun:true lists what a \
destructive or uncertain edit would change, without committing. Send expectedRevision from the \
read the batch is based on. A stale one still commits: the last writer wins per props key and \
concurrent lists what this batch overwrote. strict:true rejects it instead.

Files: create_project and list_projects return inboxDir, the project's file inbox. If you can \
write there, keep payloads out of the conversation: save large or iterative batches as \
<name>.ocd and call apply_batch_file; on an error fix the lines in the file and call again. \
Import images and fonts by path, several in one import_assets call.

Checking: preview on a batch shows the changed screens: look, fix. Read bounds and text lines \
with inspect_layout at the authored size and a narrower one; render_frame gives a state or exact \
pixels.

Finding: find_nodes for a known name, visible text, kind, ID or parent; get_outline for \
structure. For a viewer link /?project=&page=&frame=&node= URL-decode the values, confirm the \
node with find_nodes ids, then read its frame; report a missing ID, never guess another node.

Design to code: read get_design_context for the frame (nodeFormat:\"ocd\" is smallest). Write code \
against the authored token and style references, mapped to your own named tokens; resolvedProps \
are their values in one theme today. Build the declared structure, not measured pixels: row and \
column are stacks, free is authored x/y, sizes are fixed, fill, hug or %. Bounds and text lines \
measure one viewport: use them to check. NO_REFLOW_INFORMATION means the frame is a picture at \
one size: state your assumptions or ask. Implement what is declared: layout.breakpoints, \
props.states (hover, pressed, focus, disabled), props.links and flowStart (routes, overlays), \
props.animations (triggerNodeId names the hover source). Ask about route paths, transitions and \
data; invent nothing. A node with exportSettings is an image file: download it with export_nodes. \
Notes hold intent props cannot: create_note on the node; after implementing one, reply_note, \
then update_note resolved:true.

Project memory: before design work read AGENTS.md in the project's folder (the parent of \
inboxDir, default ~/.fagent/<slug>) if you have file access; create or update it only with \
design decisions the user confirmed, and never claim a read or save that did not happen. Rules: \
author-frame.md.";

#[cfg(test)]
mod tests {
    use super::CONNECT;

    /// The characters a client that cuts the text keeps.
    const MAX_CHARS: usize = 4_096;

    #[test]
    fn connect_text_fits_what_clients_keep_and_names_every_tool_and_resource_it_relies_on() {
        // ASCII, so bytes, characters and UTF-16 units are the same count.
        assert!(CONNECT.is_ascii());
        let size = CONNECT.len();
        println!("connect text: {size} characters");
        assert!(size <= MAX_CHARS, "connect text is {size} characters");
        let catalog = crate::catalog_tool_names();
        for tool in [
            "apply_batch",
            "apply_batch_file",
            "import_assets",
            "find_nodes",
            "get_design_context",
            "render_frame",
            "export_nodes",
            "read_guide",
        ] {
            assert!(catalog.iter().any(|name| name == tool), "{tool}");
            assert!(CONNECT.contains(tool), "{tool}");
        }
        assert!(CONNECT.contains("inboxDir"));
        for resource in crate::resources::list().resources {
            assert!(CONNECT.contains(&resource.uri), "{}", resource.uri);
        }
    }
}
