//! The text the process list is filtered by, typed after `/`.

use crate::console::{BACKSPACE, ENTER};

/// Text that the names of the processes shown must contain, and whether the user is typing it.
#[derive(Clone, Default, PartialEq, Eq, Debug)]
pub struct Filter {
	text: String,
	editing: bool,
}

impl Filter {
	/// The text names must contain; empty lets every process through.
	pub fn text(&self) -> &str {
		&self.text
	}

	/// Whether there is no text and none is typed, which lets every process through.
	pub fn is_clear(&self) -> bool {
		self.text.is_empty() && !self.editing
	}

	/// Whether keys go into the text.
	pub fn is_editing(&self) -> bool {
		self.editing
	}

	/// The filter with its text open to typing.
	pub fn opened(self) -> Self {
		Self {
			editing: true,
			..self
		}
	}

	/// The filter after a key typed into it: Enter keeps the text and ends the typing, Backspace takes off the last
	/// character, and other printable characters are added.
	pub fn typed(mut self, key: char) -> Self {
		match key {
			ENTER => self.editing = false,
			BACKSPACE => {
				self.text.pop();
			}
			_ if !key.is_control() => self.text.push(key),
			_ => {}
		}
		self
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn typed(text: &str) -> Filter {
		text.chars().fold(Filter::default().opened(), Filter::typed)
	}

	#[test]
	fn typed_characters_make_the_text_and_backspace_takes_off_the_last() {
		assert_eq!(typed("svcx\u{8}").text(), "svc");
	}

	#[test]
	fn enter_keeps_the_text_and_ends_typing() {
		let filter = typed("svc\r");

		assert_eq!(filter.text(), "svc");
		assert!(!filter.is_editing());
	}
}
