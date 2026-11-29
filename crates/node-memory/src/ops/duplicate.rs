//! `duplicate_subtree` in `Candidate::apply` order: the virtual-id guard, the shared
//! planner (`validate::plan_duplicate`) on the pre-operation state, then one `create`
//! per copy in pre-order, so every copy gets `create_node`'s checks and delta tracking.
use super::Txn;
use crate::checks;
use fagent_scene_input::validate::plan_duplicate;
use fagent_scene_input::Result;

impl Txn<'_> {
    pub(super) fn duplicate(
        &mut self,
        at: usize,
        id: &str,
        prefix: &str,
        parent_id: Option<&str>,
        index: Option<usize>,
    ) -> Result<()> {
        checks::not_virtual(id, parent_id)?;
        let max = self.max_nodes;
        let plan = plan_duplicate(&*self.store, id, prefix, parent_id, index, max)?;
        for c in &plan.copies {
            let parent = c.parent_id.as_deref();
            self.create(&c.id, &c.kind, parent, &c.props, c.index)?;
        }
        self.id_map.insert(at, plan.id_map);
        Ok(())
    }
}
