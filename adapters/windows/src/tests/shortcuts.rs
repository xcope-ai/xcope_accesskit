// Copyright 2026 The AccessKit Authors. All rights reserved.
// Licensed under the Apache License, Version 2.0 (found in
// the LICENSE-APACHE file) or the MIT license (found in
// the LICENSE-MIT file), at your option.

use accesskit::{Action, ActivationHandler, Node, NodeId, Role, TreeId, TreeInfo, TreeUpdate};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::Variant::{VARIANT, VT_BSTR},
        UI::Accessibility::*,
    },
    core::*,
};

use super::{scope, simple::NullActionHandler};
use crate::{Adapter, util::QueuedEvent};

const WINDOW_TITLE: &str = "Shortcuts test";

const WINDOW_ID: NodeId = NodeId(0);
const WITH_SHORTCUT_ID: NodeId = NodeId(1);
const WITHOUT_SHORTCUT_ID: NodeId = NodeId(2);

/// The shortcut the initial tree gives the "Reopen" button, in the
/// `aria-keyshortcuts` grammar rather than the Windows one (`Ctrl+Shift+T`).
const INITIAL_SHORTCUT: &str = "Control+Shift+T";

/// Two alternatives separated by a space, one with a modifier (`Meta`) that
/// has a different Windows name (`Win`).
const UPDATED_SHORTCUT: &str = "Control+K Meta+K";

fn make_button(label: &str, shortcut: Option<&str>, access_key: Option<&str>) -> Node {
    let mut node = Node::new(Role::Button);
    node.set_label(label);
    node.add_action(Action::Focus);
    if let Some(shortcut) = shortcut {
        node.set_keyboard_shortcut(shortcut);
    }
    if let Some(access_key) = access_key {
        node.set_access_key(access_key);
    }
    node
}

fn tree(shortcut: &str, access_key: &str) -> TreeUpdate {
    let mut root = Node::new(Role::Window);
    root.set_children(vec![WITH_SHORTCUT_ID, WITHOUT_SHORTCUT_ID]);
    TreeUpdate {
        nodes: vec![
            (WINDOW_ID, root),
            (
                WITH_SHORTCUT_ID,
                make_button("Reopen", Some(shortcut), Some(access_key)),
            ),
            (WITHOUT_SHORTCUT_ID, make_button("Plain", None, None)),
        ],
        tree: Some(TreeInfo::new(WINDOW_ID)),
        tree_id: TreeId::ROOT,
        focus: WITH_SHORTCUT_ID,
    }
}

struct ShortcutsActivationHandler;

impl ActivationHandler for ShortcutsActivationHandler {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        Some(tree(INITIAL_SHORTCUT, "R"))
    }
}

fn find_button(
    uia: &IUIAutomation,
    root: &IUIAutomationElement,
    name: &str,
) -> Result<IUIAutomationElement> {
    let walker = unsafe { uia.ControlViewWalker() }?;
    let mut child = unsafe { walker.GetFirstChildElement(root) };
    while let Ok(element) = child {
        let element_name: String = unsafe { element.CurrentName() }?.try_into().unwrap();
        if element_name == name {
            return Ok(element);
        }
        child = unsafe { walker.GetNextSiblingElement(&element) };
    }
    panic!("no child named {name}");
}

/// `AcceleratorKey` carries the keyboard shortcut byte for byte, as Chromium,
/// Firefox and the Core Accessibility API Mappings do for
/// `aria-keyshortcuts`.
#[test]
fn keyboard_shortcut_is_the_accelerator_key_verbatim() -> Result<()> {
    scope(
        WINDOW_TITLE,
        ShortcutsActivationHandler {},
        NullActionHandler {},
        |s| {
            let root = unsafe { s.uia.ElementFromHandle(s.window.0) }?;

            let button = find_button(&s.uia, &root, "Reopen")?;
            let accelerator_key: String = unsafe { button.CurrentAcceleratorKey() }?
                .try_into()
                .unwrap();
            assert_eq!(accelerator_key, INITIAL_SHORTCUT);
            let access_key: String = unsafe { button.CurrentAccessKey() }?.try_into().unwrap();
            assert_eq!(access_key, "R");

            let button = find_button(&s.uia, &root, "Plain")?;
            let accelerator_key: String = unsafe { button.CurrentAcceleratorKey() }?
                .try_into()
                .unwrap();
            assert_eq!(accelerator_key, "");
            let access_key: String = unsafe { button.CurrentAccessKey() }?.try_into().unwrap();
            assert_eq!(access_key, "");

            Ok(())
        },
    )
}

fn bstr(value: &VARIANT) -> String {
    let value = unsafe { &value.Anonymous.Anonymous };
    assert_eq!(value.vt, VT_BSTR);
    let value: &BSTR = unsafe { &value.Anonymous.bstrVal };
    String::from_utf16(value).unwrap()
}

/// The property-changed events an update queues, read from the queue rather
/// than through a UIA client, so no window or event handler is involved. Both
/// the old and the new `AcceleratorKey` must be the shortcut exactly as the
/// tree gave it, so this also runs under Wine, where the UIA-client test above
/// cannot.
#[test]
fn changing_the_keyboard_shortcut_raises_property_changed_events_verbatim() {
    let mut adapter = Adapter::new(HWND(std::ptr::null_mut()), false, NullActionHandler {});
    // Activate the adapter the way UIA does, by asking for the root. The
    // result would be handed to UIA by `UiaReturnRawElementProvider`; that
    // call needs a real window, and this test only wants the tree to exist.
    let _ = adapter.handle_wm_getobject(
        WPARAM(0),
        LPARAM(UiaRootObjectId as isize),
        &mut ShortcutsActivationHandler {},
    );

    let events = adapter
        .update_if_active(|| tree(UPDATED_SHORTCUT, "E"))
        .unwrap();

    let mut accelerator_key = None;
    let mut access_key = None;
    for event in events.0 {
        if let QueuedEvent::PropertyChanged {
            property_id,
            old_value,
            new_value,
            ..
        } = event
        {
            if property_id == UIA_AcceleratorKeyPropertyId {
                assert!(accelerator_key.is_none());
                accelerator_key = Some((bstr(&old_value), bstr(&new_value)));
            } else if property_id == UIA_AccessKeyPropertyId {
                assert!(access_key.is_none());
                access_key = Some((bstr(&old_value), bstr(&new_value)));
            }
        }
    }
    assert_eq!(
        accelerator_key,
        Some((INITIAL_SHORTCUT.into(), UPDATED_SHORTCUT.into()))
    );
    assert_eq!(access_key, Some(("R".into(), "E".into())));
}
