// Copyright 2026 The AccessKit Authors. All rights reserved.
// Licensed under the Apache License, Version 2.0 (found in
// the LICENSE-APACHE file) or the MIT license (found in
// the LICENSE-MIT file), at your option.

//! The macOS forms of a node's keyboard shortcuts.
//!
//! `Node::keyboard_shortcut` is the equivalent of `aria-keyshortcuts`, whose
//! grammar names keys by their UI Events `KeyboardEvent.key` values:
//! `Meta+Shift+T`, several shortcuts separated by spaces. macOS offers two
//! places for it:
//!
//! - `AXKeyShortcutsValue`, a string on any element: the Core Accessibility
//!   API Mappings' AX API mapping of `aria-keyshortcuts`, exposed by both
//!   WebKit and Chromium. WebKit renames the two keys no Apple keyboard
//!   labels the UI Events way, `Meta` to `Command` and `Alt` to `Option`, and
//!   copies everything else through; [`mac_key_shortcuts`] does the same.
//! - `AXMenuItemCmdChar` and `AXMenuItemCmdModifiers`, the attributes an
//!   `NSMenuItem` publishes for its key equivalent, which is how VoiceOver
//!   reads the shortcut of a native menu item. They describe one shortcut of
//!   a character key, so [`menu_item_key_equivalent`] answers only for a
//!   value that is exactly that.
//!
//! This file depends on nothing but `std`, so its tests can also be run
//! outside the crate: `rustc --edition 2024 --test src/shortcut.rs`.

/// The macOS name for the key the UI Events key value `key` names, or `None`
/// where macOS spells it the same way. Matched without regard to ASCII case,
/// as WebKit's `platformNameForShortcutKey` does.
fn mac_key_name(key: &str) -> Option<&'static str> {
    if key.eq_ignore_ascii_case("Meta") {
        Some("Command")
    } else if key.eq_ignore_ascii_case("Alt") {
        Some("Option")
    } else {
        None
    }
}

/// `shortcuts`, a value of `Node::keyboard_shortcut`, as `AXKeyShortcutsValue`
/// carries it: `Meta` and `Alt` renamed, delimiters and every other key name
/// copied through verbatim, so a malformed value is spoken as it was written.
/// This is WebKit's `AXCoreObject::keyShortcutsPlatformString`.
pub(crate) fn mac_key_shortcuts(shortcuts: &str) -> String {
    let mut result = String::with_capacity(shortcuts.len());
    let mut key_start = 0;
    for (i, c) in shortcuts.char_indices() {
        if c == '+' || c.is_ascii_whitespace() {
            let key = &shortcuts[key_start..i];
            result.push_str(mac_key_name(key).unwrap_or(key));
            result.push(c);
            key_start = i + c.len_utf8();
        }
    }
    let key = &shortcuts[key_start..];
    result.push_str(mac_key_name(key).unwrap_or(key));
    result
}

/// The `AXMenuItemModifiers` bits, from `HIServices/AXAttributeConstants.h`.
/// Command is implied unless `NO_COMMAND` is set.
pub(crate) mod menu_item_modifiers {
    pub(crate) const SHIFT: u32 = 1 << 0;
    pub(crate) const OPTION: u32 = 1 << 1;
    pub(crate) const CONTROL: u32 = 1 << 2;
    pub(crate) const NO_COMMAND: u32 = 1 << 3;
}

/// A menu item's key equivalent, as `AXMenuItemCmdChar` and
/// `AXMenuItemCmdModifiers` publish it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MenuItemKeyEquivalent {
    /// The character key, as its key cap shows it: a letter's capital.
    pub(crate) character: char,
    /// The `AXMenuItemModifiers` mask.
    pub(crate) modifiers: u32,
}

/// The key equivalent a menu item with the keyboard shortcut `shortcuts`
/// has, when that value is exactly one shortcut in the ARIA grammar whose key
/// is a single character and whose modifiers are among the four a Mac
/// keyboard has (`Meta`, `Shift`, `Alt`, `Control`), each at most once.
///
/// `None` for anything else: several shortcuts, which a key equivalent
/// cannot hold; `AltGraph`, which has no Mac modifier; and named keys such as
/// `F5` or `ArrowUp`, which `NSMenuItem` publishes through
/// `AXMenuItemCmdVirtualKey` and `AXMenuItemCmdGlyph` instead of a character.
pub(crate) fn menu_item_key_equivalent(shortcuts: &str) -> Option<MenuItemKeyEquivalent> {
    use menu_item_modifiers::*;

    // Several shortcuts, separated by whitespace, need no check of their own:
    // a part holding a separator is neither a modifier's name nor a single
    // character, so the checks below refuse it.
    let shortcut = shortcuts.trim_matches(|c: char| c.is_ascii_whitespace());
    let mut parts = shortcut.split('+');
    let key = parts.next_back()?;
    let mut has_command = false;
    let mut modifiers = 0;
    for part in parts {
        let bit = if part.eq_ignore_ascii_case("Meta") {
            if has_command {
                return None;
            }
            has_command = true;
            continue;
        } else if part.eq_ignore_ascii_case("Shift") {
            SHIFT
        } else if part.eq_ignore_ascii_case("Alt") {
            OPTION
        } else if part.eq_ignore_ascii_case("Control") {
            CONTROL
        } else {
            return None;
        };
        if modifiers & bit != 0 {
            return None;
        }
        modifiers |= bit;
    }
    if !has_command {
        modifiers |= NO_COMMAND;
    }

    let mut chars = key.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else {
        return None;
    };
    let mut upper = c.to_uppercase();
    let character = match (upper.next(), upper.next()) {
        (Some(u), None) => u,
        _ => c,
    };
    Some(MenuItemKeyEquivalent {
        character,
        modifiers,
    })
}

#[cfg(test)]
mod tests {
    use super::{menu_item_modifiers::*, *};

    #[test]
    fn meta_and_alt_take_the_names_on_apple_keyboards() {
        assert_eq!(mac_key_shortcuts("Meta+Alt+T"), "Command+Option+T");
        assert_eq!(mac_key_shortcuts("meta+alt+t"), "Command+Option+t");
    }

    #[test]
    fn other_keys_and_the_delimiters_are_copied_through() {
        assert_eq!(
            mac_key_shortcuts("Control+Shift+ArrowUp  Meta+F"),
            "Control+Shift+ArrowUp  Command+F"
        );
        assert_eq!(mac_key_shortcuts("Cmd + T"), "Cmd + T");
        assert_eq!(mac_key_shortcuts(""), "");
    }

    fn equivalent(character: char, modifiers: u32) -> Option<MenuItemKeyEquivalent> {
        Some(MenuItemKeyEquivalent {
            character,
            modifiers,
        })
    }

    #[test]
    fn command_is_implied_and_its_absence_is_marked() {
        assert_eq!(menu_item_key_equivalent("Meta+T"), equivalent('T', 0));
        assert_eq!(menu_item_key_equivalent("T"), equivalent('T', NO_COMMAND));
        assert_eq!(
            menu_item_key_equivalent("Control+T"),
            equivalent('T', CONTROL | NO_COMMAND)
        );
    }

    #[test]
    fn each_modifier_sets_its_bit() {
        assert_eq!(
            menu_item_key_equivalent("Meta+Shift+Alt+Control+T"),
            equivalent('T', SHIFT | OPTION | CONTROL)
        );
        assert_eq!(
            menu_item_key_equivalent("Shift+Meta+t"),
            equivalent('T', SHIFT)
        );
        assert_eq!(menu_item_key_equivalent("Meta+,"), equivalent(',', 0));
        assert_eq!(menu_item_key_equivalent(" Meta+T "), equivalent('T', 0));
    }

    #[test]
    fn values_a_key_equivalent_cannot_hold_have_none() {
        assert_eq!(menu_item_key_equivalent(""), None);
        assert_eq!(menu_item_key_equivalent("Meta+T Meta+R"), None);
        assert_eq!(menu_item_key_equivalent("Meta+F5"), None);
        assert_eq!(menu_item_key_equivalent("Meta+ArrowUp"), None);
        assert_eq!(menu_item_key_equivalent("AltGraph+E"), None);
        assert_eq!(menu_item_key_equivalent("Meta+Meta+T"), None);
        assert_eq!(menu_item_key_equivalent("Shift+Shift+T"), None);
        assert_eq!(menu_item_key_equivalent("Meta+"), None);
        assert_eq!(menu_item_key_equivalent("Cmd+T"), None);
        assert_eq!(menu_item_key_equivalent("Meta"), None);
    }
}
