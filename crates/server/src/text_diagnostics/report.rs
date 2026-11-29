//! How many measured overflow items a response shows. A job's scene stores every item (up to
//! 500, counted beyond that by its summary); a render record and the context reads built on it
//! show [`REPORTED`], warnings before info; `inspect_layout` pages the stored list.
use super::budget::{is_item, is_warning, SUMMARY};
use serde_json::{json, Value};

/// Overflow items a job record shows, with its summary counting the rest as omitted.
pub(crate) const REPORTED: usize = 12;
/// Largest `diagnosticsLimit` of one `inspect_layout` page.
pub(crate) const MAX_PAGE: usize = 500;

/// A job record's diagnostics from its scene's: every other diagnostic as is, [`REPORTED`]
/// overflow items in their stored order (the first warnings, then the first info items while
/// room remains), and the summary with `reportedNodes`/`omittedNodes` matching.
pub(crate) fn reported(scene: &Value) -> Value {
    let Some(list) = scene.as_array() else {
        return scene.clone();
    };
    let items = list.iter().filter(|d| is_item(d)).count();
    if items <= REPORTED {
        return scene.clone();
    }
    let dropped = (items - REPORTED) as u64;
    let warnings = list.iter().filter(|d| is_item(d) && is_warning(d)).count();
    let mut room = [REPORTED.min(warnings), REPORTED.saturating_sub(warnings)];
    let mut out = Vec::with_capacity(list.len());
    for diagnostic in list {
        if is_item(diagnostic) {
            let slot = &mut room[usize::from(!is_warning(diagnostic))];
            if *slot == 0 {
                continue;
            }
            *slot -= 1;
        }
        let mut diagnostic = diagnostic.clone();
        if diagnostic["code"] == SUMMARY {
            diagnostic["reportedNodes"] = json!(REPORTED);
            diagnostic["omittedNodes"] =
                json!(diagnostic["omittedNodes"].as_u64().unwrap_or(0) + dropped);
        }
        out.push(diagnostic);
    }
    Value::Array(out)
}

/// One page of overflow items: every other diagnostic stays, items `offset..offset+limit`
/// remain. Returns the page metadata when the items do not all fit on this page.
pub(crate) fn page(diagnostics: &mut Vec<Value>, offset: usize, limit: usize) -> Option<Value> {
    let total = items(diagnostics);
    if offset == 0 && total <= limit {
        return None;
    }
    // The offset is caller input with no upper bound: saturate instead of overflowing.
    let end = offset.saturating_add(limit);
    let mut index = 0;
    diagnostics.retain(|d| {
        if !is_item(d) {
            return true;
        }
        index += 1;
        index > offset && index <= end
    });
    let next = (end < total).then_some(end);
    Some(json!({"offset":offset,"limit":limit,"total":total,"nextOffset":next}))
}

/// Overflow items in `diagnostics`.
pub(crate) fn items(diagnostics: &[Value]) -> usize {
    diagnostics.iter().filter(|d| is_item(d)).count()
}

/// Page metadata once a byte budget kept the first `kept` of the `shown` items of a page:
/// `nextOffset` resumes after the last item kept, so a client following it sees every item.
/// A budget that keeps none of them stays at `offset` and sets `budgetTooSmall`: the client
/// must raise the budget, since following the page would otherwise skip what it dropped.
pub(crate) fn resume(
    meta: Option<Value>,
    offset: usize,
    limit: usize,
    shown: usize,
    kept: usize,
) -> Option<Value> {
    if kept >= shown {
        return meta;
    }
    let mut meta = meta.unwrap_or_else(|| json!({"offset":offset,"limit":limit,"total":shown}));
    meta["nextOffset"] = json!(offset + kept);
    if kept == 0 {
        meta["budgetTooSmall"] = json!(true);
    }
    Some(meta)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text_diagnostics::budget::ITEMS;

    /// Items alternate between both codes: records and pages count them together.
    fn job(items: usize) -> Value {
        let mut list: Vec<Value> = (0..items)
            .map(|i| json!({"code":ITEMS[i % 2],"nodeId":format!("t{i}")}))
            .collect();
        list.insert(0, json!("STATE_NOT_DECLARED"));
        list.push(json!({"code":SUMMARY,"reportedNodes":items,"omittedNodes":0}));
        Value::Array(list)
    }

    #[test]
    fn records_show_twelve_items_and_count_the_rest() {
        assert_eq!(reported(&job(12)), job(12));
        let shown = reported(&job(20));
        let list = shown.as_array().unwrap();
        assert_eq!(list.len(), 1 + 12 + 1);
        assert_eq!(list[0], "STATE_NOT_DECLARED");
        assert_eq!(list[12]["nodeId"], "t11");
        assert_eq!(list[13]["reportedNodes"], 12);
        assert_eq!(list[13]["omittedNodes"], 8);
    }

    /// A record keeps warnings even when [`REPORTED`] info items come first.
    #[test]
    fn records_keep_warnings_before_earlier_info_items() {
        let mut list: Vec<Value> = (0..REPORTED)
            .map(|i| json!({"code":ITEMS[1],"severity":"info","nodeId":format!("i{i}")}))
            .collect();
        list.push(json!({"code":ITEMS[0],"severity":"warning","nodeId":"w"}));
        list.push(json!({"code":SUMMARY,"reportedNodes":REPORTED + 1,"omittedNodes":0}));
        let shown = reported(&Value::Array(list));
        let shown = shown.as_array().unwrap();
        assert_eq!(items(shown), REPORTED);
        assert_eq!(shown[REPORTED - 1]["nodeId"], "w", "stored order holds");
        assert_eq!(shown[REPORTED - 2]["nodeId"], format!("i{}", REPORTED - 2));
        assert_eq!(shown[REPORTED]["omittedNodes"], 1);
    }

    #[test]
    fn pages_cover_every_item_once() {
        let mut first = job(20).as_array().unwrap().clone();
        assert_eq!(
            page(&mut first, 0, 12),
            Some(json!({"offset":0,"limit":12,"total":20,"nextOffset":12}))
        );
        let mut second = job(20).as_array().unwrap().clone();
        let meta = page(&mut second, 12, 12).unwrap();
        assert_eq!(meta["nextOffset"], Value::Null);
        let ids: Vec<_> = first
            .iter()
            .chain(&second)
            .filter_map(|d| d["nodeId"].as_str())
            .collect();
        assert_eq!(ids.len(), 20);
        assert_eq!(
            second.len(),
            1 + 8 + 1,
            "other diagnostics and the summary stay"
        );
        let mut whole = job(3).as_array().unwrap().clone();
        assert_eq!(page(&mut whole, 0, 12), None);
        assert_eq!(whole.len(), 5);
    }

    /// A budget that keeps no item of a page does not advance past them.
    #[test]
    fn a_budget_that_keeps_no_item_stays_at_the_offset() {
        let mut list = job(20).as_array().unwrap().clone();
        let meta = page(&mut list, 0, 12);
        let meta = resume(meta, 0, 12, 12, 0).unwrap();
        assert_eq!(meta["nextOffset"], 0);
        assert_eq!(meta["budgetTooSmall"], true);
        let meta = resume(None, 4, 12, 3, 0).unwrap();
        assert_eq!(
            meta,
            json!({"offset":4,"limit":12,"total":3,"nextOffset":4,"budgetTooSmall":true})
        );
        // Nothing shown, nothing to resume.
        assert_eq!(resume(None, 0, 12, 0, 0), None);
    }

    #[test]
    fn an_offset_past_every_item_shows_none() {
        let mut list = job(3).as_array().unwrap().clone();
        let meta = page(&mut list, usize::MAX, 12).unwrap();
        assert_eq!(meta["nextOffset"], Value::Null);
        assert_eq!(
            list.len(),
            2,
            "only the other diagnostic and the summary stay"
        );
    }
}
