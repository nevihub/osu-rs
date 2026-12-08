//! The order of the drawables under the hit object container.
//!
//! lazer: osu.Game/Rulesets/UI/HitObjectContainer.cs `HitObjectContainer.Compare`
//!
//! ```text
//! // Put earlier hitobjects towards the end of the list, so they handle input first
//! int i = yObj.HitObject.StartTime.CompareTo(xObj.HitObject.StartTime);
//! return i == 0 ? CompareReverseChildID(x, y) : i;
//! ```
//!
//! and lazer: osu-framework osu.Framework/Graphics/Containers/CompositeDrawable.cs `CompositeDrawable.CompareReverseChildID`: compare
//! `Depth` (`y.Depth.CompareTo(x.Depth)`; every hit object has Depth 0), then `y.ChildID.CompareTo(x.ChildID)`. The list is drawn from
//! its first child to its last, so of two objects on one StartTime the one added to the container later is drawn behind.
//!
//! The tree sorts a parent's children by Depth descending, then ChildID ascending (`CompositeDrawable.Compare`, the default) and has no
//! per-parent comparer, so the container's children are given depths that make that default order equal `HitObjectContainer.Compare`:
//! the first child in lazer's list gets the highest depth. `ChildID` stays what `AddInternal` gave it.

use osu_ui::{NodeId, Tree};
use std::cmp::Ordering;

/// lazer: `HitObjectContainer.Compare` for two hit objects: the same as lazer, `Less` means `x` comes first in the list (drawn first,
/// behind). `x_child_id` and `y_child_id` are the `Drawable.ChildID`s, which a container hands out in the order children are added.
pub fn compare(x_start: f64, x_child_id: u64, y_start: f64, y_child_id: u64) -> Ordering {
    // `yObj.HitObject.StartTime.CompareTo(xObj.HitObject.StartTime)`, then `CompareReverseChildID` (equal depths): `y.ChildID.CompareTo(x.ChildID)`
    y_start.total_cmp(&x_start).then(y_child_id.cmp(&x_child_id))
}

/// The hit object drawables of one hit object container, with their start times.
#[derive(Default)]
pub struct HitObjectOrder {
    container: Option<NodeId>,
    entries: Vec<(NodeId, f64)>,
}

impl HitObjectOrder {
    pub fn new(container: NodeId) -> HitObjectOrder {
        HitObjectOrder { container: Some(container), entries: Vec::new() }
    }

    /// `node` was just added under the container (a new child, so the highest `ChildID`): sorts the container's children by
    /// `HitObjectContainer.Compare`. Drawables that left the container are forgotten.
    pub fn added(&mut self, tree: &mut Tree, node: NodeId, start_time: f64) {
        let container = self.container.expect("a HitObjectOrder made with new()");
        // a freed node's id can come back as a new drawable: the newest entry stands
        self.entries.retain(|(n, _)| *n != node && tree.node(*n).parent == Some(container) && tree.node(*n).child_id != 0);
        self.entries.push((node, start_time));
        self.entries.sort_by(|a, b| compare(a.1, tree.node(a.0).child_id, b.1, tree.node(b.0).child_id));
        let n = self.entries.len();
        for (i, (id, _)) in self.entries.iter().enumerate() {
            // `ChangeInternalChildDepth` keeps the ChildID and does nothing when the depth is the same
            tree.change_child_depth(*id, (n - i) as f32);
        }
    }
}
