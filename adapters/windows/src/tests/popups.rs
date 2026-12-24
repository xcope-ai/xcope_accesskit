// Copyright 2026 The AccessKit Authors. All rights reserved.
// Licensed under the Apache License, Version 2.0 (found in
// the LICENSE-APACHE file) or the MIT license (found in
// the LICENSE-MIT file), at your option.

use accesskit::{Action, ActivationHandler, Node, NodeId, Role, TreeId, TreeInfo, TreeUpdate};
use windows::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    UI::Accessibility::*,
};

use super::simple::NullActionHandler;
use crate::{Adapter, util::QueuedEvent};

const WINDOW_ID: NodeId = NodeId(0);
const TRIGGER_ID: NodeId = NodeId(1);
const LIST_ID: NodeId = NodeId(2);
const OPTION_ID: NodeId = NodeId(3);

/// A combo box, and while it is `open` its list, whose option has the focus.
/// Shut, the list is gone and the combo box has the focus back.
fn tree(open: bool) -> TreeUpdate {
    let mut root = Node::new(Role::Window);
    let mut trigger = Node::new(Role::ComboBox);
    trigger.set_label("Color");
    trigger.set_expanded(open);
    trigger.add_action(Action::Focus);
    let mut nodes = vec![(TRIGGER_ID, trigger)];
    if open {
        root.set_children(vec![TRIGGER_ID, LIST_ID]);
        let mut list = Node::new(Role::ListBox);
        list.set_children(vec![OPTION_ID]);
        let mut option = Node::new(Role::ListBoxOption);
        option.set_label("Red");
        option.add_action(Action::Focus);
        nodes.push((LIST_ID, list));
        nodes.push((OPTION_ID, option));
    } else {
        root.set_children(vec![TRIGGER_ID]);
    }
    nodes.push((WINDOW_ID, root));
    TreeUpdate {
        nodes,
        tree: Some(TreeInfo::new(WINDOW_ID)),
        tree_id: TreeId::ROOT,
        focus: if open { OPTION_ID } else { TRIGGER_ID },
    }
}

struct PopupActivationHandler;

impl ActivationHandler for PopupActivationHandler {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        Some(tree(true))
    }
}

/// A popup that closes and hands the focus back to its trigger in one update
/// tells of the focus first and of the collapse after it. Told the other way
/// about, Narrator says neither.
///
/// Read from the queue rather than through a UIA client, as the forms event
/// test is, so this also runs under Wine.
#[test]
fn a_popup_that_closes_tells_of_the_focus_before_the_collapse() {
    let mut adapter = Adapter::new(HWND(std::ptr::null_mut()), true, NullActionHandler {});
    let _ = adapter.handle_wm_getobject(
        WPARAM(0),
        LPARAM(UiaRootObjectId as isize),
        &mut PopupActivationHandler,
    );

    let events = adapter.update_if_active(|| tree(false)).unwrap().0;
    let at = |wanted: &dyn Fn(&QueuedEvent) -> bool| {
        let mut found = events.iter().enumerate().filter(|(_, event)| wanted(event));
        let (at, _) = found.next().expect("the event was not queued");
        assert!(found.next().is_none(), "the event was queued twice");
        at
    };
    let focus = at(&|event| {
        matches!(
            event,
            QueuedEvent::Simple { event_id, .. } if *event_id == UIA_AutomationFocusChangedEventId
        )
    });
    let collapse = at(&|event| {
        matches!(
            event,
            QueuedEvent::PropertyChanged { property_id, .. }
                if *property_id == UIA_ExpandCollapseExpandCollapseStatePropertyId
        )
    });
    assert!(focus < collapse, "the collapse was told before the focus");
}
