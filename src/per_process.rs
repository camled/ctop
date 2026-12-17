//! Something learned once about each running process and forgotten when the process ends.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, DefaultHasher};

use crate::processes::{ProcessKey, ProcessTable};

/// Hashing with fixed keys: the keys come from the system, not from someone who could pick colliding ones, and random
/// keys would load the system's random number generator into the process.
type FixedHasher = BuildHasherDefault<DefaultHasher>;

/// What was learned about each process, kept for its life.
pub struct PerProcess<T> {
	known: HashMap<ProcessKey, T, FixedHasher>,
}

impl<T> Default for PerProcess<T> {
	fn default() -> Self {
		Self {
			known: HashMap::default(),
		}
	}
}

impl<T> PerProcess<T> {
	/// Forgets ended processes and learns about the given processes that are new.
	pub fn follow(
		&mut self,
		table: &ProcessTable,
		processes: impl Iterator<Item = ProcessKey>,
		mut learn: impl FnMut(ProcessKey) -> T,
	) {
		self.known.retain(|&key, _| table.is_running(key));
		for key in processes {
			self.known.entry(key).or_insert_with(|| learn(key));
		}
	}

	/// What was learned about the process; `None` when nothing was yet.
	pub fn get(&self, key: ProcessKey) -> Option<&T> {
		self.known.get(&key)
	}
}
