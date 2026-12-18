//! What the user chooses with keys: the order, shape, owner and filter of the process list and the sampling interval.

use std::time::Duration;

use crate::console::{CTRL_C, ESCAPE};
use crate::filter::Filter;
use crate::owners::Owner;
use crate::processes::SortKey;
use crate::shown::{Arrangement, Selection};

/// Sampling intervals the user can step through.
const INTERVALS: [Duration; 7] = [
	Duration::from_millis(500),
	Duration::from_millis(1000),
	Duration::from_millis(1500),
	Duration::from_millis(2000),
	Duration::from_millis(3000),
	Duration::from_millis(5000),
	Duration::from_millis(10000),
];
const DEFAULT_INTERVAL: usize = 2;
/// Key that ends the program, unless it is typed into the filter.
pub const QUIT_KEY: char = 'q';
/// Key that switches between the plain list and the tree.
pub const TREE_KEY: char = 't';
/// Key that steps through the owners of the processes shown: all, the user's, the system's.
pub const OWNER_KEY: char = 'u';
/// Key that opens the filter to typing.
pub const FILTER_KEY: char = '/';

/// Keys that choose the order of the process list, with what the key help says they do.
pub const SORT_KEYS: [(char, SortKey, &str); 3] = [
	('c', SortKey::Cpu, "Sort by CPU"),
	('m', SortKey::Memory, "Sort by memory"),
	('d', SortKey::Disk, "Sort by disk"),
];

/// What the user chose with keys.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Settings {
	pub sort: SortKey,
	pub arrangement: Arrangement,
	/// The owner of the processes shown; `None` for all.
	pub owner: Option<Owner>,
	pub filter: Filter,
	/// Index into `INTERVALS`.
	interval: usize,
}

impl Default for Settings {
	fn default() -> Self {
		Self {
			sort: SortKey::Cpu,
			arrangement: Arrangement::List,
			owner: None,
			filter: Filter::default(),
			interval: DEFAULT_INTERVAL,
		}
	}
}

impl Settings {
	/// The settings after the key, or `None` when the key ends the program: Ctrl+C always, Escape when there is no
	/// filter to clear, and `q` when it is not typed into the filter. Keys that set nothing leave the settings as they
	/// are.
	pub fn after_key(self, key: char) -> Option<Self> {
		match key {
			CTRL_C => None,
			ESCAPE if self.filter.is_clear() => None,
			ESCAPE => Some(Self {
				filter: Filter::default(),
				..self
			}),
			_ if self.filter.is_editing() => Some(Self {
				filter: self.filter.typed(key),
				..self
			}),
			_ => self.after_command(key.to_ascii_lowercase()),
		}
	}

	/// The settings after a key that is not typed into the filter, in lower case; `None` for the quit key.
	fn after_command(self, key: char) -> Option<Self> {
		Some(match key {
			QUIT_KEY => return None,
			FILTER_KEY => Self {
				filter: self.filter.opened(),
				..self
			},
			OWNER_KEY => Self {
				owner: self.next_owner(),
				..self
			},
			TREE_KEY => Self {
				arrangement: self.arrangement.other(),
				..self
			},
			'+' | '=' => Self {
				interval: (self.interval + 1).min(INTERVALS.len() - 1),
				..self
			},
			'-' | '_' => Self {
				interval: self.interval.saturating_sub(1),
				..self
			},
			key => match SORT_KEYS.iter().find(|&&(sort_key, ..)| sort_key == key) {
				Some(&(_, sort, _)) => Self { sort, ..self },
				None => self,
			},
		})
	}

	/// The owner the owner key steps to: all, the user's, the system's, and all again.
	pub fn next_owner(&self) -> Option<Owner> {
		match self.owner {
			None => Some(Owner::User),
			Some(Owner::User) => Some(Owner::System),
			Some(Owner::System) => None,
		}
	}

	/// The processes to show.
	pub fn selection(&self) -> Selection<'_> {
		Selection {
			sort: self.sort,
			arrangement: self.arrangement,
			name: self.filter.text(),
			owner: self.owner,
		}
	}

	/// Time between samples.
	pub fn interval(&self) -> Duration {
		INTERVALS[self.interval]
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	/// The settings after the keys, from the default ones; `None` when a key ends the program.
	fn after(keys: &str) -> Option<Settings> {
		keys.chars()
			.try_fold(Settings::default(), Settings::after_key)
	}

	#[test]
	fn sort_key_works_in_either_case() {
		assert_eq!(after("M").unwrap().sort, SortKey::Memory);
		assert_eq!(after("d").unwrap().sort, SortKey::Disk);
	}

	#[test]
	fn interval_steps_stop_at_the_ends() {
		let longest = after(&"+".repeat(INTERVALS.len())).unwrap();

		assert_eq!(longest.interval(), INTERVALS[INTERVALS.len() - 1]);
		assert_eq!(longest.clone().after_key('+'), Some(longest));
	}

	#[test]
	fn keys_typed_into_the_filter_change_nothing_else_and_do_not_quit() {
		let typed = after("/tq").unwrap();

		assert_eq!(typed.filter.text(), "tq");
		assert_eq!(typed.arrangement, Arrangement::List);
	}

	#[test]
	fn escape_clears_the_filter_before_it_quits() {
		assert_eq!(after("/svc\r\u{1b}"), Some(Settings::default()));
		assert_eq!(after("/svc\u{1b}"), Some(Settings::default()));
		assert_eq!(after("/svc\u{1b}\u{1b}"), None);
	}

	#[test]
	fn q_and_ctrl_c_quit() {
		assert_eq!(after("q"), None);
		assert_eq!(after("/\u{3}"), None);
	}

	#[test]
	fn owner_key_steps_through_user_system_and_all() {
		assert_eq!(after("u").unwrap().owner, Some(Owner::User));
		assert_eq!(after("uU").unwrap().owner, Some(Owner::System));
		assert_eq!(after("uuu"), Some(Settings::default()));
	}

	#[test]
	fn tree_key_switches_between_tree_and_list() {
		assert_eq!(after("t").unwrap().arrangement, Arrangement::Tree);
		assert_eq!(after("tT").unwrap().arrangement, Arrangement::List);
	}

	#[test]
	fn other_keys_change_nothing() {
		assert_eq!(after("x"), Some(Settings::default()));
	}
}
