use super::*;
use crate::state::Config;
use fagent_storage::Store;

/// Storage that cannot give the committed revision back (here one it never had) ends the
/// picture, not the result: `preview` names the revision and the reason.
#[tokio::test]
async fn a_revision_that_cannot_be_read_is_an_error_in_the_preview_alone() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::open(root.path()).unwrap();
    let project = store.create_project("gone", "Gone").unwrap();
    let state = AppState::new(store, Config::new(root.path().into(), 0));
    let done = json!({"projectId":project.id(),"committedRevision":9,"changedIds":["a"]});
    let (about, png) = look(&state, None, &done, 256).await;
    assert_eq!(about["revision"], 9);
    assert_eq!(about["error"]["code"], "REVISION_UNAVAILABLE", "{about}");
    assert!(png.is_none() && about.get("nodeIds").is_none());
}
