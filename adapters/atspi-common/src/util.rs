// Copyright 2022 The AccessKit Authors. All rights reserved.
// Licensed under the Apache License, Version 2.0 (found in
// the LICENSE-APACHE file) or the MIT license (found in
// the LICENSE-MIT file), at your option.

use accesskit::{Point, Rect, ScrollHint};
use accesskit_consumer::{NodeRef, TextPosition, TextRange};
use atspi_common::{CoordType, Granularity, ScrollType};

use crate::Error;

#[derive(Clone, Copy, Default, Debug)]
pub struct WindowBounds {
    pub outer: Rect,
    pub inner: Rect,
}

impl WindowBounds {
    pub fn new(outer: Rect, inner: Rect) -> Self {
        Self { outer, inner }
    }

    pub(crate) fn accesskit_point_to_atspi_point(
        &self,
        point: Point,
        parent: Option<NodeRef>,
        coord_type: CoordType,
    ) -> Point {
        let origin = self.origin(parent, coord_type);
        Point::new(origin.x + point.x, origin.y + point.y)
    }

    pub(crate) fn atspi_point_to_accesskit_point(
        &self,
        point: Point,
        parent: Option<NodeRef>,
        coord_type: CoordType,
    ) -> Point {
        let origin = self.origin(parent, coord_type);
        Point::new(point.x - origin.x, point.y - origin.y)
    }

    fn origin(&self, parent: Option<NodeRef>, coord_type: CoordType) -> Point {
        match coord_type {
            CoordType::Screen => self.inner.origin(),
            CoordType::Window => Point::ZERO,
            CoordType::Parent => {
                if let Some(parent) = parent {
                    let parent_origin = parent.bounding_box().unwrap_or_default().origin();
                    Point::new(-parent_origin.x, -parent_origin.y)
                } else {
                    self.inner.origin()
                }
            }
        }
    }
}

pub(crate) fn text_position_from_offset<'a>(
    node: &'a NodeRef,
    offset: i32,
) -> Option<TextPosition<'a>> {
    let index = offset.try_into().ok()?;
    node.text_position_from_global_usv_index(index)
}

pub(crate) fn text_range_from_offset<'a>(
    node: &'a NodeRef,
    offset: i32,
    granularity: Granularity,
) -> Result<TextRange<'a>, Error> {
    let start_offset = text_position_from_offset(node, offset).ok_or(Error::IndexOutOfRange)?;
    let start = match granularity {
        Granularity::Char => start_offset,
        Granularity::Line if start_offset.is_line_start() => start_offset,
        Granularity::Line => start_offset.backward_to_line_start(),
        Granularity::Paragraph if start_offset.is_paragraph_start() => start_offset,
        Granularity::Paragraph => start_offset.backward_to_paragraph_start(),
        Granularity::Sentence => return Err(Error::UnsupportedTextGranularity),
        Granularity::Word if start_offset.is_word_start() => start_offset,
        Granularity::Word => start_offset.backward_to_word_start(),
    };
    let end = match granularity {
        Granularity::Char if start_offset.is_document_end() => start_offset,
        Granularity::Char => start.forward_to_character_end(),
        Granularity::Line => start.forward_to_line_end(),
        Granularity::Paragraph => start.forward_to_paragraph_end(),
        Granularity::Sentence => return Err(Error::UnsupportedTextGranularity),
        Granularity::Word => start.forward_to_word_end(),
    };
    let mut range = start.to_degenerate_range();
    range.set_end(end);
    Ok(range)
}

pub(crate) fn text_range_from_offsets<'a>(
    node: &'a NodeRef,
    start_offset: i32,
    end_offset: i32,
) -> Option<TextRange<'a>> {
    let start = text_position_from_offset(node, start_offset)?;
    let end = if end_offset == -1 {
        node.document_range().end()
    } else {
        text_position_from_offset(node, end_offset)?
    };

    let mut range = start.to_degenerate_range();
    range.set_end(end);
    Some(range)
}

pub(crate) fn text_range_bounds_from_offsets(
    node: &NodeRef,
    start_offset: i32,
    end_offset: i32,
) -> Option<Rect> {
    text_range_from_offsets(node, start_offset, end_offset)?
        .bounding_boxes()
        .into_iter()
        .reduce(|rect1, rect2| rect1.union(rect2))
}

pub(crate) fn atspi_scroll_type_to_scroll_hint(scroll_type: ScrollType) -> Option<ScrollHint> {
    match scroll_type {
        ScrollType::TopLeft => Some(ScrollHint::TopLeft),
        ScrollType::BottomRight => Some(ScrollHint::BottomRight),
        ScrollType::TopEdge => Some(ScrollHint::TopEdge),
        ScrollType::BottomEdge => Some(ScrollHint::BottomEdge),
        ScrollType::LeftEdge => Some(ScrollHint::LeftEdge),
        ScrollType::RightEdge => Some(ScrollHint::RightEdge),
        ScrollType::Anywhere => None,
    }
}

/// Spells a node's keyboard shortcut as the key binding of an AT-SPI action.
///
/// `Node::keyboard_shortcut` carries the `aria-keyshortcuts` grammar:
/// alternatives separated by spaces, each one a run of modifiers and then one
/// key, joined by `+`, every name a DOM `KeyboardEvent.key` value
/// (`Control+Shift+T`, `Alt+ArrowDown`, `Delete`). An action's key binding is
/// instead the string GTK 3 published through `AtkAction` and Orca still
/// parses: three fields separated by `;` - the mnemonic, the full menu path
/// and the accelerator - with the accelerator in `gtk_accelerator_parse`
/// syntax. The shortcut goes in the third field and the first two are left
/// empty, so `Control+Shift+T` becomes `;;<Control><Shift>T`.
///
/// The empty fields are what keep the binding honest. Orca reads a binding
/// with no `;` as a mnemonic whenever it lacks a Control modifier, so a bare
/// `Delete` would be announced as the item's mnemonic; in the third field it
/// is announced as its shortcut. Letters are written upper-case, which
/// `gtk_accelerator_parse` folds, because Orca matches the last key pressed
/// against a binding by its upper-cased key name.
///
/// Only the first alternative is spelled, as a GTK accelerator holds one.
/// Returns `None` when that alternative names a modifier or key with no GTK
/// accelerator spelling (`AltGraph`, a non-ASCII character), rather than
/// publish a binding no client could parse; the untranslated value remains
/// available as the `keyshortcuts` object attribute.
pub(crate) fn key_binding_from_keyboard_shortcut(shortcut: &str) -> Option<String> {
    let shortcut = shortcut.split_ascii_whitespace().next()?;
    let mut names = shortcut.split('+');
    let key = names.next_back()?;
    let mut accelerator = String::new();
    for modifier in names {
        accelerator.push_str(match modifier {
            "Control" => "<Control>",
            "Shift" => "<Shift>",
            "Alt" => "<Alt>",
            // The DOM reports the Super key of a Linux keyboard as `Meta`,
            // and as `OS` in older browsers.
            "Meta" | "OS" => "<Super>",
            _ => return None,
        });
    }
    accelerator.push_str(&keysym_name_from_key_value(key)?);
    Some(format!(";;{accelerator}"))
}

/// The X keysym name GTK accelerators use for a DOM `KeyboardEvent.key`
/// value, or `None` for a key this translation does not know.
fn keysym_name_from_key_value(key: &str) -> Option<String> {
    let mut chars = key.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        if c.is_ascii_alphanumeric() {
            return Some(c.to_ascii_uppercase().to_string());
        }
        let name = match c {
            '!' => "exclam",
            '"' => "quotedbl",
            '#' => "numbersign",
            '$' => "dollar",
            '%' => "percent",
            '&' => "ampersand",
            '\'' => "apostrophe",
            '(' => "parenleft",
            ')' => "parenright",
            '*' => "asterisk",
            ',' => "comma",
            '-' => "minus",
            '.' => "period",
            '/' => "slash",
            ':' => "colon",
            ';' => "semicolon",
            '<' => "less",
            '=' => "equal",
            '>' => "greater",
            '?' => "question",
            '@' => "at",
            '[' => "bracketleft",
            '\\' => "backslash",
            ']' => "bracketright",
            '^' => "asciicircum",
            '_' => "underscore",
            '`' => "grave",
            '{' => "braceleft",
            '|' => "bar",
            '}' => "braceright",
            '~' => "asciitilde",
            _ => return None,
        };
        return Some(name.into());
    }
    if let Some(number) = key.strip_prefix('F') {
        if !number.is_empty() && number.len() <= 2 && number.bytes().all(|b| b.is_ascii_digit()) {
            return Some(key.into());
        }
    }
    let name = match key {
        // ARIA spells these two by name, since a literal space separates
        // alternatives and a literal `+` separates keys.
        "Space" => "space",
        "Plus" => "plus",
        "Enter" => "Return",
        "Tab" => "Tab",
        "Backspace" => "BackSpace",
        "Delete" => "Delete",
        "Escape" => "Escape",
        "Insert" => "Insert",
        "Home" => "Home",
        "End" => "End",
        "PageUp" => "Page_Up",
        "PageDown" => "Page_Down",
        "ArrowUp" => "Up",
        "ArrowDown" => "Down",
        "ArrowLeft" => "Left",
        "ArrowRight" => "Right",
        "ContextMenu" => "Menu",
        "Pause" => "Pause",
        "PrintScreen" => "Print",
        "ScrollLock" => "Scroll_Lock",
        "Help" => "Help",
        _ => return None,
    };
    Some(name.into())
}

#[cfg(test)]
mod tests {
    use super::key_binding_from_keyboard_shortcut as binding;

    #[test]
    fn modifiers_and_a_letter() {
        assert_eq!(binding("Control+D").as_deref(), Some(";;<Control>D"));
        assert_eq!(
            binding("Control+Shift+t").as_deref(),
            Some(";;<Control><Shift>T")
        );
        assert_eq!(binding("Meta+K").as_deref(), Some(";;<Super>K"));
    }

    #[test]
    fn named_keys_take_their_keysym_names() {
        assert_eq!(binding("Delete").as_deref(), Some(";;Delete"));
        assert_eq!(binding("Alt+ArrowDown").as_deref(), Some(";;<Alt>Down"));
        assert_eq!(binding("PageDown").as_deref(), Some(";;Page_Down"));
        assert_eq!(binding("Shift+Space").as_deref(), Some(";;<Shift>space"));
        assert_eq!(binding("Control+Plus").as_deref(), Some(";;<Control>plus"));
        assert_eq!(binding("F5").as_deref(), Some(";;F5"));
        assert_eq!(binding("Control+.").as_deref(), Some(";;<Control>period"));
        assert_eq!(binding("Enter").as_deref(), Some(";;Return"));
    }

    #[test]
    fn only_the_first_alternative_is_spelled() {
        assert_eq!(binding("Control+Z Meta+Z").as_deref(), Some(";;<Control>Z"));
    }

    #[test]
    fn untranslatable_shortcuts_publish_nothing() {
        assert_eq!(binding(""), None);
        assert_eq!(binding("AltGraph+E"), None);
        assert_eq!(binding("Control+\u{e9}"), None);
        assert_eq!(binding("Control+Unidentified"), None);
        assert_eq!(binding("Control+"), None);
        assert_eq!(binding("Fn"), None);
    }
}
