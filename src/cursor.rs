//! The cursor on the process list: the process the user selected with the arrow keys and the part of the list in view.

use crate::console::Move;
use crate::monitor::Monitor;
use crate::processes::ProcessKey;

/// The selected process, which the cursor follows as the list changes order, and the first row in view. Without a
/// selection the list shows from its top, the busiest first.
#[derive(Default, Debug)]
pub struct Cursor {
	selected: Option<ProcessKey>,
	/// Where the selected process is in the list shown.
	position: usize,
	/// The first row in view.
	top: usize,
	/// Rows in view in the last frame, which a page move goes by.
	rows: usize,
}

impl Cursor {
	/// The selected process; `None` until the user moves the cursor.
	pub fn selected(&self) -> Option<ProcessKey> {
		self.selected
	}

	/// The first row in view.
	pub fn top(&self) -> usize {
		self.top
	}

	/// The row in view of the selected process, counted from the first in view.
	pub fn selected_row(&self) -> Option<usize> {
		self.selected.map(|_| self.position - self.top)
	}

	/// Moves the cursor along the list shown; the first move only selects the first row in view.
	pub fn go(&mut self, step: Move, monitor: &Monitor) {
		let Some(last) = monitor.shown_count().checked_sub(1) else {
			return;
		};
		let page = self.rows.max(1);
		let from = self.position;
		self.position = match (self.selected, step) {
			(None, Move::Up | Move::Down) => from,
			(_, Move::Up) => from.saturating_sub(1),
			(_, Move::Down) => from + 1,
			(_, Move::PageUp) => from.saturating_sub(page),
			(_, Move::PageDown) => from + page,
			(_, Move::Home) => 0,
			(_, Move::End) => last,
		}
		.min(last);
		self.selected = monitor.shown_key(self.position);
		self.scroll_to_selected();
	}

	/// Drops the selection, which shows the list from its top again.
	pub fn hide(&mut self) {
		*self = Self {
			rows: self.rows,
			..Self::default()
		};
	}

	/// Finds the selected process in the list shown, which may have changed order, and keeps it in the `rows` in view.
	/// When the process is no longer shown, the cursor stays in its place, on the process that took it.
	pub fn follow(&mut self, monitor: &Monitor, rows: usize) {
		self.rows = rows;
		let count = monitor.shown_count();
		if let Some(key) = self.selected {
			match monitor.shown_position(key) {
				Some(position) => self.position = position,
				None if count > 0 => {
					self.position = self.position.min(count - 1);
					self.selected = monitor.shown_key(self.position);
				}
				None => {}
			}
		}
		self.top = self.top.min(count.saturating_sub(rows));
		self.scroll_to_selected();
	}

	fn scroll_to_selected(&mut self) {
		if self.selected.is_none() {
			return;
		}
		if self.position < self.top {
			self.top = self.position;
		} else if self.position >= self.top + self.rows {
			self.top = self.position + 1 - self.rows.max(1);
		}
	}
}
