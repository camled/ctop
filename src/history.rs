//! Recent samples of a reading, for a graph over time.

/// Samples kept: more than a graph on the widest console shows.
pub const CAPACITY: usize = 512;

/// A sample of two stacked parts: the lower part and the whole the two make together, in the reading's own unit.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Stack {
	pub lower: f32,
	pub whole: f32,
}

/// The latest samples, the oldest overwritten first.
pub struct History {
	samples: [Stack; CAPACITY],
	/// Index the next sample goes to.
	next: usize,
	len: usize,
}

impl History {
	/// A history with no samples.
	pub fn new() -> Self {
		Self {
			samples: [Stack::default(); CAPACITY],
			next: 0,
			len: 0,
		}
	}

	/// Adds the newest sample.
	pub fn push(&mut self, sample: Stack) {
		self.samples[self.next] = sample;
		self.next = (self.next + 1) % CAPACITY;
		self.len = (self.len + 1).min(CAPACITY);
	}

	/// The latest `count` samples or as many as there are, oldest first.
	pub fn latest(&self, count: usize) -> impl ExactSizeIterator<Item = Stack> + '_ {
		let count = count.min(self.len);
		let start = (self.next + CAPACITY - count) % CAPACITY;
		(0..count).map(move |offset| self.samples[(start + offset) % CAPACITY])
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	fn sample(whole: usize) -> Stack {
		Stack {
			lower: 0.0,
			whole: whole as f32,
		}
	}

	fn wholes(samples: impl Iterator<Item = Stack>) -> Vec<f32> {
		samples.map(|sample| sample.whole).collect()
	}

	#[test]
	fn latest_gives_the_newest_samples_oldest_first() {
		let mut history = History::new();
		(1..=5).for_each(|whole| history.push(sample(whole)));

		assert_eq!(wholes(history.latest(3)), [3.0, 4.0, 5.0]);
	}

	#[test]
	fn latest_gives_no_more_samples_than_were_pushed() {
		let mut history = History::new();
		history.push(sample(1));

		assert_eq!(history.latest(10).count(), 1);
	}

	#[test]
	fn full_history_drops_the_oldest_samples() {
		let mut history = History::new();
		(0..CAPACITY + 2).for_each(|whole| history.push(sample(whole)));

		assert_eq!(wholes(history.latest(CAPACITY).take(1)), [2.0]);
	}
}
