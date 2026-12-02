// Copyright 2026 The AccessKit Authors. All rights reserved.
// Licensed under the Apache License, Version 2.0 (found in
// the LICENSE-APACHE file) or the MIT license (found in
// the LICENSE-MIT file), at your option.

use accesskit::{
    Action, ActivationHandler, Invalid, Node, NodeId, Role, TreeId, TreeInfo, TreeUpdate,
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        System::Variant::{VARIANT, VT_BOOL},
        UI::Accessibility::*,
    },
    core::*,
};

use super::{scope, simple::NullActionHandler};
use crate::{Adapter, util::QueuedEvent};

const WINDOW_TITLE: &str = "Forms test";

const WINDOW_ID: NodeId = NodeId(0);
const FIELD_ID: NodeId = NodeId(1);
const HELPER_ID: NodeId = NodeId(2);
const ERROR_ID: NodeId = NodeId(3);
const OTHER_FIELD_ID: NodeId = NodeId(4);

const HELPER_TEXT: &str = "Five digits";
const ERROR_TEXT: &str = "Too short";

fn text_input(label: &str) -> Node {
    let mut node = Node::new(Role::TextInput);
    node.set_label(label);
    node.set_value("12");
    node.add_action(Action::Focus);
    node
}

fn text(value: &str) -> Node {
    let mut node = Node::new(Role::Label);
    node.set_value(value);
    node
}

/// A postcode field described by a helper text and, while `in_error`,
/// invalid, described by its error message too and naming it as its error
/// message; and another field, valid and related to nothing.
fn tree(in_error: bool) -> TreeUpdate {
    let mut root = Node::new(Role::Window);
    root.set_children(vec![FIELD_ID, HELPER_ID, ERROR_ID, OTHER_FIELD_ID]);
    let mut field = text_input("Postcode");
    if in_error {
        field.set_invalid(Invalid::True);
        field.set_described_by(vec![HELPER_ID, ERROR_ID]);
        field.set_error_message(ERROR_ID);
    } else {
        field.set_described_by(vec![HELPER_ID]);
    }
    TreeUpdate {
        nodes: vec![
            (WINDOW_ID, root),
            (FIELD_ID, field),
            (HELPER_ID, text(HELPER_TEXT)),
            (ERROR_ID, text(ERROR_TEXT)),
            (OTHER_FIELD_ID, text_input("City")),
        ],
        tree: Some(TreeInfo::new(WINDOW_ID)),
        tree_id: TreeId::ROOT,
        focus: FIELD_ID,
    }
}

struct FormsActivationHandler {
    in_error: bool,
}

impl ActivationHandler for FormsActivationHandler {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        Some(tree(self.in_error))
    }
}

fn find_element(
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

fn names(elements: &IUIAutomationElementArray) -> Result<Vec<String>> {
    let length = unsafe { elements.Length() }?;
    (0..length)
        .map(|index| {
            let element = unsafe { elements.GetElement(index) }?;
            Ok(unsafe { element.CurrentName() }?.try_into().unwrap())
        })
        .collect()
}

/// A field in error is not valid for its form, a field that is not in error
/// is, though nothing told it so; the field's `DescribedBy` names its
/// describing nodes and its `ControllerFor` its error message, and its
/// `FullDescription` is composed from the describing nodes.
#[test]
fn a_field_in_error_reads_invalid_and_names_its_description_and_error() -> Result<()> {
    scope(
        WINDOW_TITLE,
        FormsActivationHandler { in_error: true },
        NullActionHandler {},
        |s| {
            let root = unsafe { s.uia.ElementFromHandle(s.window.0) }?;

            let field = find_element(&s.uia, &root, "Postcode")?;
            assert!(!unsafe { field.CurrentIsDataValidForForm() }?.as_bool());
            assert_eq!(
                names(&unsafe { field.CurrentDescribedBy() }?)?,
                [HELPER_TEXT, ERROR_TEXT]
            );
            assert_eq!(
                names(&unsafe { field.CurrentControllerFor() }?)?,
                [ERROR_TEXT]
            );
            let description = unsafe {
                field
                    .cast::<IUIAutomationElement6>()?
                    .CurrentFullDescription()
            }?;
            assert_eq!(description.to_string(), [HELPER_TEXT, ERROR_TEXT].join(" "));

            let other = find_element(&s.uia, &root, "City")?;
            assert!(unsafe { other.CurrentIsDataValidForForm() }?.as_bool());
            assert_eq!(names(&unsafe { other.CurrentDescribedBy() }?)?.len(), 0);
            assert_eq!(names(&unsafe { other.CurrentControllerFor() }?)?.len(), 0);

            Ok(())
        },
    )
}

/// A `VARIANT` holding a boolean, read without `VariantToBoolean`, which
/// Wine does not implement. Panics on any other type, an unanswered
/// property's `VT_EMPTY` among them.
fn boolean(value: &VARIANT) -> bool {
    let value = unsafe { &value.Anonymous.Anonymous };
    assert_eq!(value.vt, VT_BOOL);
    unsafe { value.Anonymous.boolVal }.as_bool()
}

/// The property-changed events putting the field in error queues, read from
/// the queue rather than through a UIA client, so no window or event handler
/// is involved and this also runs under Wine. `IsDataValidForForm` goes
/// from TRUE, answered while the field was valid, to FALSE; `DescribedBy`
/// and `ControllerFor` each change once, and the valid field raises none.
#[test]
fn putting_a_field_in_error_raises_its_property_changed_events() {
    let mut adapter = Adapter::new(HWND(std::ptr::null_mut()), false, NullActionHandler {});
    // Activate the adapter the way UIA does, by asking for the root, as the
    // shortcut events test does.
    let _ = adapter.handle_wm_getobject(
        WPARAM(0),
        LPARAM(UiaRootObjectId as isize),
        &mut FormsActivationHandler { in_error: false },
    );

    let events = adapter.update_if_active(|| tree(true)).unwrap();

    let mut validity = Vec::new();
    let mut described_by = 0;
    let mut controller_for = 0;
    for event in events.0 {
        if let QueuedEvent::PropertyChanged {
            property_id,
            old_value,
            new_value,
            ..
        } = event
        {
            if property_id == UIA_IsDataValidForFormPropertyId {
                validity.push((boolean(&old_value), boolean(&new_value)));
            } else if property_id == UIA_DescribedByPropertyId {
                described_by += 1;
            } else if property_id == UIA_ControllerForPropertyId {
                controller_for += 1;
            }
        }
    }
    assert_eq!(validity, [(true, false)]);
    assert_eq!(described_by, 1);
    assert_eq!(controller_for, 1);
}
