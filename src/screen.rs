//! Frames of text lines, shown by rewriting only the lines that changed since the previous frame.

use std::fmt::{self, Write};
use std::io;

use crate::console::{Console, Size};

/// Clears the whole line before it is written, so a shorter line leaves nothing of the longer one before it. Clearing
/// after writing would erase the last character of a full line, because the cursor stays on the last column.
const CLEAR_LINE: &str = "\x1b[2K";
/// The default style, which every line starts and ends with, so the next line's clearing uses the default background.
pub const RESET: &str = "\x1b[0m";

/// Lines of one frame; their buffers are reused from frame to frame.
#[derive(Default)]
pub struct Frame {
	lines: Vec<String>,
	used: usize,
}

impl Frame {
	/// Starts a new frame with no lines.
	pub fn clear(&mut self) {
		self.used = 0;
	}

	/// Appends a line that holds at most `width` visible characters.
	pub fn line(&mut self, width: usize) -> Line<'_> {
		if self.used == self.lines.len() {
			self.lines.push(String::new());
		}
		let text = &mut self.lines[self.used];
		text.clear();
		self.used += 1;
		Line {
			text,
			room: width,
			style: RESET,
			background: "",
		}
	}

	/// Number of lines in the frame.
	pub fn len(&self) -> usize {
		self.used
	}

	fn lines(&self) -> &[String] {
		&self.lines[..self.used]
	}
}

/// A line being written; visible characters beyond its width are dropped.
pub struct Line<'a> {
	text: &'a mut String,
	room: usize,
	/// The style in effect, so setting it again adds nothing.
	style: &'static str,
	/// A background set after every style, so it lasts across styles that reset it.
	background: &'static str,
}

impl Line<'_> {
	/// Sets the style of the text that follows with a VT sequence, which takes no room; a full style, as each sequence
	/// replaces the one before it.
	pub fn style(&mut self, sequence: &'static str) {
		if sequence != self.style {
			self.text.push_str(sequence);
			self.text.push_str(self.background);
			self.style = sequence;
		}
	}

	/// Sets a background, as a VT sequence, under the rest of the line, whatever styles follow.
	pub fn underlay(&mut self, background: &'static str) {
		self.background = background;
		self.text.push_str(background);
	}

	/// Appends text, as far as there is room.
	pub fn text(&mut self, text: &str) {
		text.chars().for_each(|character| self.push(character));
	}

	/// Appends formatted text, as far as there is room.
	pub fn print(&mut self, text: fmt::Arguments) {
		// Writing into a `Line` cannot fail: it drops what does not fit.
		let _ = self.write_fmt(text);
	}

	/// Appends a character as many times as given, as far as there is room.
	pub fn repeat(&mut self, character: char, count: usize) {
		let count = count.min(self.room);
		self.text.extend(std::iter::repeat_n(character, count));
		self.room -= count;
	}

	/// Appends exactly `width` characters: the text padded with spaces, or cut with an ellipsis when longer.
	pub fn fit(&mut self, text: impl Iterator<Item = char> + Clone, width: usize) {
		// Counts no further than needed to tell whether the text fits: command lines can be very long.
		let length = text.clone().take(width + 1).count();
		if length <= width {
			text.for_each(|character| self.push(character));
			self.repeat(' ', width - length);
		} else if width > 0 {
			text.take(width - 1)
				.for_each(|character| self.push(character));
			self.push('…');
		}
	}

	/// Draws into the next `width` cells only: text beyond them is dropped, and what the drawing leaves is filled with
	/// spaces.
	pub fn cell(&mut self, width: usize, draw: impl FnOnce(&mut Self)) {
		let width = width.min(self.room);
		let after = self.room - width;
		self.room = width;
		draw(self);
		self.repeat(' ', self.room);
		self.room = after;
	}

	/// Room left on the line.
	pub fn room(&self) -> usize {
		self.room
	}

	/// Appends a character, a control character as a space: a line break or an escape sequence, as in the command line
	/// of a process given a script, would act on the console instead of showing.
	fn push(&mut self, character: char) {
		if self.room > 0 {
			self.text.push(if character.is_control() {
				' '
			} else {
				character
			});
			self.room -= 1;
		}
	}
}

impl Write for Line<'_> {
	fn write_str(&mut self, text: &str) -> fmt::Result {
		text.chars().for_each(|character| self.push(character));
		Ok(())
	}
}

/// What the console shows now, to compare the next frame with.
#[derive(Default)]
pub struct Screen {
	shown: Frame,
	size: Option<Size>,
	output: String,
}

impl Screen {
	/// Shows the frame, writing only the lines that differ from what is shown; takes the frame's lines and leaves it the
	/// old ones to reuse.
	pub fn show(&mut self, frame: &mut Frame, size: Size, console: &mut Console) -> io::Result<()> {
		self.output.clear();
		if self.size != Some(size) {
			self.size = Some(size);
			self.shown.clear();
			self.output.push_str("\x1b[2J");
		}
		// Rows below the window would land on its last row and overwrite it.
		let rows = frame.len().max(self.shown.len()).min(size.height);
		for row in 0..rows {
			let line = frame.lines().get(row).map_or("", String::as_str);
			if self.shown.lines().get(row).map(String::as_str) != Some(line) {
				// Writing into a `String` cannot fail.
				let _ = write!(self.output, "\x1b[{};1H{CLEAR_LINE}{line}{RESET}", row + 1);
			}
		}
		if !self.output.is_empty() {
			console.write(&self.output)?;
		}
		std::mem::swap(&mut self.shown, frame);
		Ok(())
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn control_characters_show_as_spaces() {
		let mut frame = Frame::default();

		frame.line(20).fit("a\nb\t\u{1b}[2J\u{9b}c".chars(), 10);

		assert_eq!(frame.lines(), ["a b  [2J c"]);
	}
}
