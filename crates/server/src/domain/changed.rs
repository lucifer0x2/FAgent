//! What an MCP client is told a large batch changed. The full `changedIds` stays in the commit
//! event, the prerender choice, history and stored replays; a client reads most of it only to
//! find what it did not ask for. Above `LISTED_CHANGES` IDs its result therefore has
//! `changedCount` and `collateralIds`: the changed nodes that no operation targets or creates,
//! such as what a deleted node held, renumbered siblings and nodes whose links went with their
//! target. Storage finds them when it commits and keeps them with the result, so a replay
//! answers like the first time whatever became of the project.
use fagent_storage::Collateral;
use serde_json::{json, Value};

/// The `collateral` of a storage result, `None` for a short list and for a result stored
/// before there was one, which was told in full.
pub struct Summary(Option<Collateral>);

impl Summary {
    /// Takes it out of `result`, whose other fields are the public ones.
    pub fn take(result: &mut Value) -> Self {
        let stored = result.as_object_mut().and_then(|r| r.remove("collateral"));
        Self(stored.and_then(|collateral| serde_json::from_value(collateral).ok()))
    }

    /// Replaces a long `changedIds` in a batch result, a preview's or a replay's.
    pub fn apply(self, result: &mut Value) {
        let (Some(collateral), Some(result)) = (self.0, result.as_object_mut()) else {
            return;
        };
        let changed = result.remove("changedIds");
        let changed = changed.as_ref().and_then(Value::as_array);
        result.insert("changedCount".into(), json!(changed.map_or(0, Vec::len)));
        if collateral.count > collateral.ids.len() {
            result.insert("collateralCount".into(), json!(collateral.count));
        }
        if collateral.count > 0 {
            result.insert("collateralIds".into(), json!(collateral.ids));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn told(mut result: Value) -> Value {
        let summary = Summary::take(&mut result);
        assert!(result.get("collateral").is_none());
        summary.apply(&mut result);
        result
    }

    #[test]
    fn a_result_is_shortened_when_storage_says_so() {
        let ids: Vec<String> = (0..30).map(|i| format!("n{i}")).collect();
        let long = json!({"committedRevision":2,"changedIds":ids});
        let with = |collateral: Value| {
            let mut result = long.clone();
            result["collateral"] = collateral;
            result
        };
        assert_eq!(
            told(with(json!({"count":25,"ids":["a","b"]}))),
            json!({"committedRevision":2,"changedCount":30,"collateralCount":25,
                "collateralIds":["a","b"]})
        );
        assert_eq!(
            told(with(json!({"count":1,"ids":["a"]}))),
            json!({"committedRevision":2,"changedCount":30,"collateralIds":["a"]})
        );
        assert_eq!(
            told(with(json!({"count":0,"ids":[]}))),
            json!({"committedRevision":2,"changedCount":30})
        );
        // Stored before there was a list: told in full, as the first time.
        assert_eq!(told(long.clone()), long);
    }
}
