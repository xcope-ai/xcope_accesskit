// Copyright 2026 The AccessKit Authors. All rights reserved.
// Licensed under the Apache License, Version 2.0 (found in
// the LICENSE-APACHE file) or the MIT license (found in
// the LICENSE-MIT file), at your option.

use accesskit::{ActivationHandler, Live, Node, NodeId, Role, TreeId, TreeInfo, TreeUpdate};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::Accessibility::*,
};

use super::simple::NullActionHandler;
use crate::{Adapter, util::QueuedEvent};

const WINDOW_ID: NodeId = NodeId(0);

/// A window, and in it a live node for each of `regions`: its role, its label
/// and its value.
fn tree(regions: &[(Role, &str, &str)]) -> TreeUpdate {
    let mut root = Node::new(Role::Window);
    let ids: Vec<NodeId> = (1..=regions.len()).map(|id| NodeId(id as u64)).collect();
    root.set_children(ids.clone());
    let mut nodes = vec![(WINDOW_ID, root)];
    for (id, (role, label, value)) in ids.into_iter().zip(regions) {
        let mut node = Node::new(*role);
        node.set_live(Live::Polite);
        node.set_label(*label);
        node.set_value(*value);
        nodes.push((id, node));
    }
    TreeUpdate {
        nodes,
        tree: Some(TreeInfo::new(WINDOW_ID)),
        tree_id: TreeId::ROOT,
        focus: WINDOW_ID,
    }
}

struct Opening;

impl ActivationHandler for Opening {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        Some(tree(&[]))
    }
}

/// A live region that comes is told of once, and where its value is its name
/// over again it has no value to a client, which would say both. One whose
/// value says something else has it, and so has a text input in one.
///
/// Read from the queue rather than through a UIA client, so that it also runs
/// under Wine.
#[test]
fn a_region_whose_value_is_its_name_has_no_value() {
    for (role, label, value, valued) in [
        (Role::Status, "Report saved", "Report saved", false),
        (Role::Status, "Upload", "40%", true),
        (Role::TextInput, "Email", "Email", true),
    ] {
        let mut adapter = Adapter::new(HWND(std::ptr::null_mut()), true, NullActionHandler {});
        let _ =
            adapter.handle_wm_getobject(WPARAM(0), LPARAM(UiaRootObjectId as isize), &mut Opening);
        let update = || tree(&[(role, label, value)]);
        let events = adapter.update_if_active(update).unwrap().0;
        let mut regions = events.iter().filter_map(|event| match event {
            QueuedEvent::Simple { element, event_id }
                if *event_id == UIA_LiveRegionChangedEventId =>
            {
                Some(element)
            }
            _ => None,
        });
        let region = regions.next().expect("nothing told of the region");
        assert!(regions.next().is_none(), "{label}: told of twice");
        let pattern = unsafe { region.GetPatternProvider(UIA_ValuePatternId) };
        assert_eq!(pattern.is_ok(), valued, "{label}, {value}");
    }
}
