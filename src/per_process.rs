//! Something learned once about each running process and forgotten when the process ends.

use std::collections::HashMap;
use std::hash::{BuildHasherDefault, DefaultHasher};

use crate::processes::{ProcessKey, ProcessTable};

/// Hashing with fixed keys: the keys come from the system, not from someone who could pick colliding ones, and random
/// keys would load the system's random number generator into the process.
type FixedHasher = BuildHasherDefault<DefaultHasher>;

/// What was learned about each process, kept for its life.
#[derive(Default)]
pub struct PerProcess<T> {
	known: HashMap<ProcessKey, T, FixedHasher>,
}

impl<T> PerProcess<T> {
	/// Forgets the processes the table no longer lists; the table changes only with a sample, so once per sample is
	/// enough.
	pub fn forget_unlisted(&mut self, table: &ProcessTable) {
		self.known.retain(|&key, _| table.find(key).is_some());
	}

	/// Learns about the given processes that are new.
	pub fn learn(
		&mut self,
		processes: impl Iterator<Item = ProcessKey>,
		mut learn: impl FnMut(ProcessKey) -> T,
	) {
		for key in processes {
			self.known.entry(key).or_insert_with(|| learn(key));
		}
	}

	/// What was learned about the process; `None` when nothing was yet.
	pub fn get(&self, key: ProcessKey) -> Option<&T> {
		self.known.get(&key)
	}
}
