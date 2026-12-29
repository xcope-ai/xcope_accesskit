// Copyright 2026 The AccessKit Authors. All rights reserved.
// Licensed under the Apache License, Version 2.0 (found in
// the LICENSE-APACHE file) or the MIT license (found in
// the LICENSE-MIT file), at your option.

use accesskit::{
    Action, ActivationHandler, Invalid, Node, NodeId, Role, TreeId, TreeInfo, TreeUpdate,
};
use std::sync::{Mutex, mpsc};
use windows as Windows;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, WPARAM},
        UI::Accessibility::*,
    },
    core::*,
};

use super::{DEFAULT_TIMEOUT, scope, simple::NullActionHandler};
use crate::{Adapter, util::QueuedEvent};

const WINDOW_ID: NodeId = NodeId(0);
const FORM_ID: NodeId = NodeId(1);
const EMAIL_ID: NodeId = NodeId(2);
const PHONE_ID: NodeId = NodeId(3);
const BUTTON_ID: NodeId = NodeId(4);
const ERROR_ID: NodeId = NodeId(5);

/// A form with "Email", "Phone" and "Send", the two fields in error for what is
/// given, and the focus where it is said to be.
fn form(email: Option<&str>, phone: Option<&str>, focus: NodeId) -> TreeUpdate {
    let field = |label: &str, why: Option<&str>| {
        let mut node = Node::new(Role::TextInput);
        node.set_label(label);
        node.add_action(Action::Focus);
        if let Some(why) = why {
            node.set_invalid(Invalid::True);
            node.set_description(why);
        }
        node
    };
    let mut root = Node::new(Role::Window);
    root.set_children(vec![FORM_ID]);
    let mut around = Node::new(Role::Form);
    around.set_children(vec![EMAIL_ID, PHONE_ID, BUTTON_ID]);
    let mut button = Node::new(Role::Button);
    button.set_label("Send");
    button.add_action(Action::Focus);
    TreeUpdate {
        // The second field first, since updates come in no order.
        nodes: vec![
            (WINDOW_ID, root),
            (FORM_ID, around),
            (PHONE_ID, field("Phone", phone)),
            (EMAIL_ID, field("Email", email)),
            (BUTTON_ID, button),
        ],
        tree: Some(TreeInfo::new(WINDOW_ID)),
        tree_id: TreeId::ROOT,
        focus,
    }
}

struct Opening(TreeUpdate);

impl ActivationHandler for Opening {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        Some(self.0.clone())
    }
}

/// An adapter over no window that a client has asked for its root, in `opening`.
fn adapter(opening: TreeUpdate) -> Adapter {
    let mut adapter = Adapter::new(HWND(std::ptr::null_mut()), true, NullActionHandler {});
    let _ = adapter.handle_wm_getobject(
        WPARAM(0),
        LPARAM(UiaRootObjectId as isize),
        &mut Opening(opening),
    );
    adapter
}

/// What an update has clients say, read from the queue rather than through a
/// UIA client, so that it also runs under Wine.
fn said(adapter: &mut Adapter, update: TreeUpdate) -> Vec<String> {
    let events = adapter.update_if_active(|| update).unwrap().0;
    let last = events.len();
    let words: Vec<String> = events
        .iter()
        .filter_map(|event| match event {
            QueuedEvent::Notification { words, .. } => Some(words.to_string()),
            _ => None,
        })
        .collect();
    let first = events
        .iter()
        .position(|event| matches!(event, QueuedEvent::Notification { .. }))
        .unwrap_or(last);
    assert_eq!(first, last - words.len(), "said before what it is about");
    words
}

/// **Why a node is refused is said as it is refused, and as the reason
/// changes**, and by its name where the focus is elsewhere; not again for the
/// same reason, nor as it is put right. Nor of a node that comes refused.
#[test]
fn a_refusal_is_said_as_it_comes() {
    let mut field = adapter(form(None, None, EMAIL_ID));
    let nobody: Vec<String> = Vec::new();
    let short = || form(Some("Too short"), None, EMAIL_ID);
    assert_eq!(said(&mut field, short()), ["Too short"], "the focused one");
    let mut typed = short();
    for (id, node) in &mut typed.nodes {
        if *id == EMAIL_ID {
            node.set_value("a");
        }
    }
    assert_eq!(said(&mut field, typed), nobody, "as somebody types on");
    let bare = form(Some("No domain"), None, EMAIL_ID);
    assert_eq!(said(&mut field, bare), ["No domain"], "for another");
    let mended = form(None, None, EMAIL_ID);
    assert_eq!(said(&mut field, mended), nobody, "put right");

    let both = form(Some("Too short"), Some("No number"), BUTTON_ID);
    let mut button = adapter(form(None, None, BUTTON_ID));
    let two = ["Email. Too short", "Phone. No number"];
    assert_eq!(said(&mut button, both.clone()), two, "both, in their order");
    let mut opened = adapter(both.clone());
    assert_eq!(said(&mut opened, both), nobody, "a form opened in error");
}

/// **Where the focus has just come to a refused node, none but the one it has
/// left is said**: a client says the new one whole, and the others as they are
/// walked to.
#[test]
fn a_refusal_is_not_said_beside_the_one_the_focus_comes_to() {
    let nobody: Vec<String> = Vec::new();
    let mut form_of = adapter(form(None, None, BUTTON_ID));
    let handed = form(Some("Too short"), Some("No number"), EMAIL_ID);
    assert_eq!(said(&mut form_of, handed), nobody, "handed to the first");
    let left = form(Some("No domain"), Some("No number"), PHONE_ID);
    assert_eq!(
        said(&mut form_of, left),
        ["Email. No domain"],
        "the one left"
    );
    let on = form(Some("Too short"), Some("No number"), BUTTON_ID);
    let judged = ["Email. Too short"];
    assert_eq!(said(&mut form_of, on), judged, "and the focus at neither");
}

/// The error message is the reason where a node names one, not the whole of its
/// description, which holds its help as well.
#[test]
fn a_refusal_is_the_error_message_where_there_is_one() {
    let tree = |refused: bool| {
        let mut update = form(None, None, EMAIL_ID);
        let mut message = Node::new(Role::Label);
        message.set_value("Too short");
        for (id, node) in &mut update.nodes {
            if *id == FORM_ID {
                node.push_child(ERROR_ID);
            }
            if *id == EMAIL_ID && refused {
                node.set_invalid(Invalid::True);
                node.set_description("Eight letters. Too short");
                node.set_error_message(ERROR_ID);
            }
        }
        update.nodes.push((ERROR_ID, message));
        update
    };
    let mut field = adapter(tree(false));
    assert_eq!(said(&mut field, tree(true)), ["Too short"]);
}

/// A client's handler, which hands on the words, the kind and the processing.
#[implement(Windows::Win32::UI::Accessibility::IUIAutomationNotificationEventHandler)]
struct Listener {
    heard: Mutex<mpsc::Sender<(String, i32, i32)>>,
}
static_assertions::assert_impl_all!(Listener: Send, Sync);

#[allow(non_snake_case)]
impl IUIAutomationNotificationEventHandler_Impl for Listener_Impl {
    fn HandleNotificationEvent(
        &self,
        _sender: Ref<IUIAutomationElement>,
        kind: NotificationKind,
        processing: NotificationProcessing,
        words: &BSTR,
        _activity: &BSTR,
    ) -> Result<()> {
        let heard = self.heard.lock().unwrap();
        let _ = heard.send((words.to_string(), kind.0, processing.0));
        Ok(())
    }
}

/// What the queue holds reaches a client, as words that neither cut off what it
/// says nor are cut off by the next.
#[test]
fn a_refusal_reaches_a_client() -> Result<()> {
    scope(
        "Refusals test",
        Opening(form(None, None, BUTTON_ID)),
        NullActionHandler {},
        |s| {
            let root = unsafe { s.uia.ElementFromHandle(s.window.0) }?;
            let client: IUIAutomation5 = s.uia.cast()?;
            let (sender, heard) = mpsc::channel();
            let listener: IUIAutomationNotificationEventHandler = Listener {
                heard: Mutex::new(sender),
            }
            .into();
            unsafe {
                client.AddNotificationEventHandler(&root, TreeScope_Subtree, None, &listener)
            }?;
            s.update_tree(form(Some("Too short"), Some("No number"), BUTTON_ID));
            let next = || heard.recv_timeout(DEFAULT_TIMEOUT).expect("nothing came");
            let as_asked = (NotificationKind_Other.0, NotificationProcessing_All.0);
            for words in ["Email. Too short", "Phone. No number"] {
                let (said, kind, processing) = next();
                assert_eq!(said, words);
                assert_eq!((kind, processing), as_asked);
            }
            unsafe { client.RemoveNotificationEventHandler(&root, &listener) }
        },
    )
}
