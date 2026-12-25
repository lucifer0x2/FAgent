//! Advisory text checks. Never reject or rewrite authored content.
mod budget;
mod fragmentation;
mod intent;
mod overflow;
#[cfg(test)]
mod overflow_policy_tests;
#[cfg(test)]
mod overflow_rounding_tests;
mod report;
mod shown;
mod spaces;
#[cfg(test)]
mod spaces_tests;
#[cfg(test)]
mod tests;
pub(crate) use budget::{fit, fit_in_place, is_overflow, BUDGET_SHARE};
pub(crate) use intent::overflow_ids;
pub(crate) use overflow::append;
pub(crate) use report::{
    items as overflow_items, page as page_overflow, reported, resume, MAX_PAGE, REPORTED,
};
pub(crate) use shown::{report as report_shown, warnings, Warnings};

use fagent_storage::{Node, Note, Snapshot};
use serde_json::Value;

/// Authored-source advisories of a context read: fragmentation, then collapsed spaces
/// fitted into a share of the read's byte `budget`.
pub(crate) fn authored(
    snapshot: &Snapshot,
    nodes: &[Node],
    frame: &str,
    budget: usize,
) -> Vec<Value> {
    let mut issues = fragmentation::authored(snapshot, nodes, frame);
    issues.extend(spaces::collapsed(nodes, frame, budget));
    issues
}

/// [`authored`] with intent read from the scoped authored nodes and notes.
pub(crate) fn authored_scoped(
    authored: &[&Node],
    notes: &[&Note],
    nodes: &[Node],
    frame: &str,
    budget: usize,
) -> Vec<Value> {
    let mut issues = fragmentation::authored_scoped(authored, notes, nodes, frame);
    issues.extend(spaces::collapsed(nodes, frame, budget));
    issues
}
