//! What the keys control: the settings and the cursor on the process list.

use crate::console::{ESCAPE, Input};
use crate::cursor::Cursor;
use crate::monitor::Monitor;
use crate::settings::Settings;

/// What the user chose with keys.
#[derive(Default)]
pub struct Controls {
	pub settings: Settings,
	pub cursor: Cursor,
	quit: bool,
}

impl Controls {
	/// Whether a key ended the program.
	pub fn quits(&self) -> bool {
		self.quit
	}

	/// Acts on what the user did: a key, or a move of the cursor.
	pub fn act_on(&mut self, input: Input, monitor: &Monitor) {
		match input {
			Input::Character(key) => self.press(key),
			Input::Move(step) => self.cursor.go(step, monitor),
			Input::Resized | Input::Ignored => {}
		}
	}

	/// Acts on a key: drops the selection, or changes the settings.
	fn press(&mut self, key: char) {
		if key == ESCAPE && self.cursor.selected().is_some() && self.settings.filter.is_clear() {
			self.cursor.hide();
			return;
		}
		match std::mem::take(&mut self.settings).after_key(key) {
			Some(settings) => self.settings = settings,
			None => self.quit = true,
		}
	}
}
