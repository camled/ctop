//! What the keys control: the settings, the cursor on the process list and what is done to the selected process.

use crate::console::{ESCAPE, Input, Move};
use crate::cursor::Cursor;
use crate::monitor::Monitor;
use crate::process_control::{self, Step};
use crate::processes::ProcessKey;
use crate::settings::Settings;

/// Key that asks to end the selected process.
pub const END_KEY: char = 'k';
/// Key that confirms ending the process.
pub const YES_KEY: char = 'y';
/// Key that lowers the priority of the selected process.
pub const LOWER_KEY: char = '[';
/// Key that raises the priority of the selected process.
pub const HIGHER_KEY: char = ']';

/// What the key help line shows instead of the keys until the next key.
#[derive(Debug)]
pub enum Notice {
	/// Whether to end the process, which only the yes key does.
	EndAsked { process: ProcessKey, name: String },
	/// The outcome of what the user did to a process.
	Told(String),
}

/// What the user chose with keys.
#[derive(Default)]
pub struct Controls {
	pub settings: Settings,
	pub cursor: Cursor,
	pub notice: Option<Notice>,
	quit: bool,
}

impl Controls {
	/// Whether a key ended the program.
	pub fn quits(&self) -> bool {
		self.quit
	}

	/// Acts on a key: answers the question asked, acts on the selected process, drops the selection, or changes the
	/// settings.
	fn press(&mut self, key: char, monitor: &Monitor) {
		if let Some(Notice::EndAsked { process, name }) = self.notice.take() {
			if key.eq_ignore_ascii_case(&YES_KEY) {
				self.end(process, &name);
			}
			return;
		}
		let selected = self
			.cursor
			.selected()
			.filter(|_| !self.settings.filter.is_editing());
		match (key.to_ascii_lowercase(), selected) {
			(END_KEY, Some(process)) => self.ask_to_end(process, monitor),
			(LOWER_KEY, Some(process)) => self.change_priority(process, Step::Lower, monitor),
			(HIGHER_KEY, Some(process)) => self.change_priority(process, Step::Higher, monitor),
			(ESCAPE, Some(_)) if self.settings.filter.is_clear() => self.cursor.hide(),
			_ => match std::mem::take(&mut self.settings).after_key(key) {
				Some(settings) => self.settings = settings,
				None => self.quit = true,
			},
		}
	}

	/// Acts on what the user did: a key, or a move of the cursor.
	pub fn act_on(&mut self, input: Input, monitor: &Monitor) {
		match input {
			Input::Character(key) => self.press(key, monitor),
			Input::Move(step) => self.go(step, monitor),
			Input::Resized | Input::Ignored => {}
		}
	}

	/// Moves the cursor, which also takes back a question asked.
	fn go(&mut self, step: Move, monitor: &Monitor) {
		self.notice = None;
		self.cursor.go(step, monitor);
	}

	fn ask_to_end(&mut self, process: ProcessKey, monitor: &Monitor) {
		self.notice = Some(Notice::EndAsked {
			process,
			name: name_of(process, monitor),
		});
	}

	fn end(&mut self, process: ProcessKey, name: &str) {
		if let Err(error) = process_control::end(process) {
			self.notice = Some(Notice::Told(format!("Could not end {name}: {error}")));
		}
	}

	fn change_priority(&mut self, process: ProcessKey, step: Step, monitor: &Monitor) {
		let name = name_of(process, monitor);
		self.notice = Some(Notice::Told(
			match process_control::change_priority(process, step) {
				Ok(class) => format!("Priority of {name}: {class}"),
				Err(error) => format!("Could not change the priority of {name}: {error}"),
			},
		));
	}
}

/// The process's name, or its id when it is no longer listed.
fn name_of(process: ProcessKey, monitor: &Monitor) -> String {
	let processes = monitor.processes();
	processes.find(process).map_or_else(
		|| process.id.to_string(),
		|listed| processes.name(listed).collect(),
	)
}
