//! Text input and dropdown widgets.

use serde::{Deserialize, Serialize};

use crate::math::Color;

/// Character filter for an [`InputField`].
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InputContentType {
    /// Accepts any non-control character; the default.
    Standard,
    /// Accepts only ASCII digits and `-`.
    IntegerNumber,
    /// Accepts only ASCII digits, `.` and `-`.
    DecimalNumber,
    /// Accepts only ASCII letters and digits.
    Alphanumeric,
}

impl Default for InputContentType {
    fn default() -> Self {
        InputContentType::Standard
    }
}

/// Line handling mode for an [`InputField`].
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum InputLineType {
    /// Single line; Enter emits `Submit` and newline characters are rejected; the default.
    SingleLine,
    /// Multiple lines; Enter is sent to character insertion instead of emitting `Submit`.
    MultiLine,
}

impl Default for InputLineType {
    fn default() -> Self {
        InputLineType::SingleLine
    }
}

/// Editable text entry widget. When focused it accepts typed characters, Backspace, Delete,
/// caret movement keys and Home/End. It emits `ValueChanged` on edits and `Submit` when Enter
/// is pressed in single-line mode.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InputField {
    /// Current content of the field; defaults to an empty string.
    pub text: String,
    /// Byte index into `text` (kept on a character boundary).
    pub caret_index: usize,
    /// Maximum number of characters; 0 means unlimited.
    pub character_limit: usize,
    /// Character filter applied to typed characters; defaults to `Standard`.
    pub content_type: InputContentType,
    /// Single-line or multi-line handling; defaults to `SingleLine`.
    pub line_type: InputLineType,
    /// Render characters as `*`.
    pub password: bool,
    /// When true, character insertion, Backspace and Delete are rejected; defaults to false.
    pub read_only: bool,
    /// When false, the field cannot be focused or edited and is drawn dimmed; defaults to true.
    pub interactable: bool,
    /// When false, the field is ignored by input and drawn with disabled colors; defaults to true.
    pub enabled: bool,
    /// Color of the displayed text, drawn at half alpha while disabled; defaults to white.
    pub text_color: Color,
    /// Fill color drawn when the entity has no enabled [`Image`](super::graphics::Image) component; defaults to rgb(28, 32,
    /// 40).
    pub background_color: Color,
}

impl Default for InputField {
    fn default() -> Self {
        Self {
            text: String::new(),
            caret_index: 0,
            character_limit: 0,
            content_type: InputContentType::Standard,
            line_type: InputLineType::SingleLine,
            password: false,
            read_only: false,
            interactable: true,
            enabled: true,
            text_color: Color::WHITE,
            background_color: Color::from_rgb8(28, 32, 40),
        }
    }
}

impl InputField {
    /// Creates a field containing `text` with the caret at the end and default settings.
    pub fn new(text: impl Into<String>) -> Self {
        let mut f = Self::default();
        f.set_text(text.into());
        f
    }

    /// Replaces the field content and moves the caret to the end (keeping it on a character
    /// boundary).
    pub fn set_text(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.caret_index = self.text.len();
        self.clamp_caret();
    }

    fn clamp_caret(&mut self) {
        if self.caret_index > self.text.len() {
            self.caret_index = self.text.len();
        }
        while self.caret_index > 0 && !self.text.is_char_boundary(self.caret_index) {
            self.caret_index -= 1;
        }
    }

    /// Returns the number of Unicode scalar values (chars) in the text.
    pub fn char_count(&self) -> usize {
        self.text.chars().count()
    }

    /// Text to display: masked with `*` when `password` is set.
    pub fn display_text(&self) -> String {
        if self.password {
            "*".repeat(self.text.chars().count())
        } else {
            self.text.clone()
        }
    }

    /// True when the content type accepts `c`.
    pub fn accepts_char(&self, c: char) -> bool {
        match self.content_type {
            InputContentType::Standard => !c.is_control(),
            InputContentType::IntegerNumber => c.is_ascii_digit() || c == '-',
            InputContentType::DecimalNumber => c.is_ascii_digit() || c == '.' || c == '-',
            InputContentType::Alphanumeric => c.is_ascii_alphanumeric(),
        }
    }

    /// Inserts a character at the caret if allowed. Returns true when the text changed.
    pub fn insert_char(&mut self, c: char) -> bool {
        if self.read_only || !self.accepts_char(c) {
            return false;
        }
        if self.line_type == InputLineType::SingleLine && (c == '\n' || c == '\r') {
            return false;
        }
        if self.character_limit > 0 && self.char_count() >= self.character_limit {
            return false;
        }
        self.clamp_caret();
        self.text.insert(self.caret_index, c);
        self.caret_index += c.len_utf8();
        true
    }

    /// Deletes the character before the caret (Backspace).
    pub fn backspace(&mut self) -> bool {
        if self.read_only {
            return false;
        }
        self.clamp_caret();
        if self.caret_index == 0 {
            return false;
        }
        let prev = self.text[..self.caret_index]
            .char_indices()
            .next_back()
            .map(|(i, _)| i)
            .unwrap_or(0);
        self.text.drain(prev..self.caret_index);
        self.caret_index = prev;
        true
    }

    /// Deletes the character after the caret (Delete).
    pub fn delete(&mut self) -> bool {
        if self.read_only {
            return false;
        }
        self.clamp_caret();
        if self.caret_index >= self.text.len() {
            return false;
        }
        let len = self.text[self.caret_index..]
            .chars()
            .next()
            .map(|c| c.len_utf8())
            .unwrap_or(0);
        self.text.drain(self.caret_index..self.caret_index + len);
        true
    }

    /// Moves the caret one character toward the start, stopping at index 0.
    pub fn move_caret_left(&mut self) {
        self.clamp_caret();
        if self.caret_index > 0 {
            self.caret_index = self.text[..self.caret_index]
                .char_indices()
                .next_back()
                .map(|(i, _)| i)
                .unwrap_or(0);
        }
    }

    /// Moves the caret one character toward the end, stopping at the end of the text.
    pub fn move_caret_right(&mut self) {
        self.clamp_caret();
        if self.caret_index < self.text.len() {
            let len = self.text[self.caret_index..]
                .chars()
                .next()
                .map(|c| c.len_utf8())
                .unwrap_or(0);
            self.caret_index += len;
        }
    }
}

crate::impl_component!(InputField, "InputField");

/// Drop-down selection widget. The header shows [`Dropdown::selected_text`] and opens a popup
/// list of `options` below the rect when clicked or activated with Enter/Space. It emits `Open`,
/// `Close` and `ValueChanged` events.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Dropdown {
    /// Labels shown in the popup list, in display order; defaults to empty.
    pub options: Vec<String>,
    /// Index into `options` of the current selection; defaults to 0. Out-of-range indices show an
    /// empty header text.
    pub selected_index: usize,
    /// Height in pixels of each popup row (clamped to at least 1.0 when laid out); defaults to
    /// 24.0.
    pub item_height: f32,
    /// When false, clicks and keys do not open the popup or change the selection; defaults to true.
    pub interactable: bool,
    /// When false, the dropdown is dimmed and ignored by input; defaults to true.
    pub enabled: bool,
    /// Whether the popup list is currently open; defaults to false.
    pub is_open: bool,
    /// Fill color of the header and popup rows (unselected rows are drawn darker); defaults to
    /// rgb(32, 36, 46).
    pub background_color: Color,
    /// Background color of the selected row in the open popup; defaults to rgb(70, 150, 255).
    pub highlight_color: Color,
    /// Color of the header label and popup option text; defaults to white.
    pub text_color: Color,
}

impl Default for Dropdown {
    fn default() -> Self {
        Self {
            options: Vec::new(),
            selected_index: 0,
            item_height: 24.0,
            interactable: true,
            enabled: true,
            is_open: false,
            background_color: Color::from_rgb8(32, 36, 46),
            highlight_color: Color::from_rgb8(70, 150, 255),
            text_color: Color::WHITE,
        }
    }
}

impl Dropdown {
    /// Creates a closed dropdown with the given options, selecting index 0.
    pub fn new(options: Vec<String>) -> Self {
        Self {
            options,
            ..Self::default()
        }
    }

    /// Creates a closed dropdown from any iterator of string-like option labels.
    pub fn with_options<I, S>(options: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        Self::new(options.into_iter().map(Into::into).collect())
    }

    /// Returns the selected option label, or an empty string when `selected_index` is out of range.
    pub fn selected_text(&self) -> &str {
        self.options
            .get(self.selected_index)
            .map(|s| s.as_str())
            .unwrap_or("")
    }

    /// Selects a valid option index. Returns true only when the selection changed; invalid indices
    /// are ignored.
    pub fn select(&mut self, index: usize) -> bool {
        if index < self.options.len() && self.selected_index != index {
            self.selected_index = index;
            return true;
        }
        if index < self.options.len() {
            self.selected_index = index;
        }
        false
    }
}

crate::impl_component!(Dropdown, "Dropdown");
