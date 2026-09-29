// Copyright 2026 The AccessKit Authors. All rights reserved.
// Licensed under the Apache License, Version 2.0 (found in
// the LICENSE-APACHE file) or the MIT license (found in
// the LICENSE-MIT file), at your option.

//! The Windows spelling of a node's keyboard shortcuts.
//!
//! `Node::keyboard_shortcut` is the equivalent of `aria-keyshortcuts`, whose
//! grammar names keys by their UI Events `KeyboardEvent.key` values:
//! `Control+Shift+T`, several shortcuts separated by spaces. Windows writes the
//! same shortcut `Ctrl+Shift+T` in its menus, and that is the spelling UIA
//! clients expect in `AcceleratorKey`.
//!
//! This file depends on nothing but `std`, so its tests can also be run
//! outside the crate: `rustc --edition 2024 --test src/shortcut.rs`.

use std::fmt::{self, Write};

/// The Windows name for the key the UI Events key value `key` names, or
/// `None` where Windows spells it the same way.
///
/// Key values are matched without regard to ASCII case, as WebKit does when
/// it renames them for macOS, so `control` is renamed as `Control` is.
fn windows_key_name(key: &str) -> Option<&'static str> {
    const RENAMED: &[(&str, &str)] = &[
        ("Control", "Ctrl"),
        // UI Events: "the Windows logo key" is what `Meta` is on Windows.
        ("Meta", "Win"),
        ("AltGraph", "AltGr"),
        ("Alt", "Alt"),
        ("Shift", "Shift"),
        ("Escape", "Esc"),
    ];
    RENAMED
        .iter()
        .find(|(value, _)| key.eq_ignore_ascii_case(value))
        .map(|(_, name)| *name)
}

fn write_key(key: &str, out: &mut impl Write) -> fmt::Result {
    if let Some(name) = windows_key_name(key) {
        return out.write_str(name);
    }
    // A character key is written as the key cap shows it, which for a
    // letter is its capital: `Control+t` is `Ctrl+T`.
    let mut chars = key.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        let mut upper = c.to_uppercase();
        if let (Some(u), None) = (upper.next(), upper.next()) {
            return out.write_char(u);
        }
    }
    out.write_str(key)
}

/// Writes `shortcuts`, a value of `Node::keyboard_shortcut`, in the spelling
/// Windows uses for an accelerator key.
///
/// Only key names are rewritten. The delimiters, `+` between the keys of one
/// shortcut and whitespace between shortcuts, are copied through verbatim and
/// anything that is not a recognized key value is kept as it was written, so a
/// value that is already in the Windows spelling, or that is not in the ARIA
/// grammar at all, reaches the reader unchanged. This is WebKit's approach to
/// the same problem on macOS (`AXCoreObject::keyShortcutsPlatformString`).
pub(crate) fn write_windows_key_shortcuts(shortcuts: &str, out: &mut impl Write) -> fmt::Result {
    let mut key_start = 0;
    for (i, c) in shortcuts.char_indices() {
        if c == '+' || c.is_ascii_whitespace() {
            write_key(&shortcuts[key_start..i], out)?;
            out.write_char(c)?;
            key_start = i + c.len_utf8();
        }
    }
    write_key(&shortcuts[key_start..], out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn windows(shortcuts: &str) -> String {
        let mut result = String::new();
        write_windows_key_shortcuts(shortcuts, &mut result).unwrap();
        result
    }

    #[test]
    fn modifiers_take_their_windows_names() {
        assert_eq!(windows("Control+Shift+T"), "Ctrl+Shift+T");
        assert_eq!(windows("Alt+Meta+D"), "Alt+Win+D");
        assert_eq!(windows("AltGraph+E"), "AltGr+E");
    }

    #[test]
    fn key_values_are_matched_without_regard_to_case() {
        assert_eq!(windows("control+shift+t"), "Ctrl+Shift+T");
    }

    #[test]
    fn a_letter_key_is_written_as_its_capital() {
        assert_eq!(windows("Control+t"), "Ctrl+T");
        assert_eq!(windows("Control+\u{e9}"), "Ctrl+\u{c9}");
    }

    #[test]
    fn named_keys_windows_spells_differently_are_renamed() {
        assert_eq!(windows("Escape"), "Esc");
    }

    #[test]
    fn other_named_keys_are_kept() {
        assert_eq!(windows("Control+Home"), "Ctrl+Home");
        assert_eq!(windows("Shift+F10"), "Shift+F10");
        assert_eq!(windows("Alt+ArrowDown"), "Alt+ArrowDown");
    }

    #[test]
    fn several_shortcuts_keep_their_separators() {
        assert_eq!(windows("Control+Shift+T Alt+T"), "Ctrl+Shift+T Alt+T");
    }

    #[test]
    fn a_value_already_in_the_windows_spelling_is_unchanged() {
        assert_eq!(windows("Ctrl+Shift+T"), "Ctrl+Shift+T");
    }

    #[test]
    fn a_value_outside_the_grammar_is_copied_through() {
        assert_eq!(windows("Ctrl + Shift + T"), "Ctrl + Shift + T");
        assert_eq!(windows("Control++"), "Ctrl++");
        assert_eq!(windows(""), "");
    }
}
