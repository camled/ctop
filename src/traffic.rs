//! Data moved through devices, as the system counts it, and the rate it moves at.

/// Bytes moved in and out, counted by the system since it started: read and written for disks, received and sent for
/// network adapters.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Traffic {
	pub incoming: u64,
	pub outgoing: u64,
}

impl Traffic {
	/// The traffic of both together.
	pub fn add(self, other: Self) -> Self {
		Self {
			incoming: self.incoming + other.incoming,
			outgoing: self.outgoing + other.outgoing,
		}
	}
}

/// Bytes moved per second, in and out.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Throughput {
	pub incoming: f32,
	pub outgoing: f32,
}

impl Throughput {
	/// Bytes moved per second in both directions.
	pub fn total(self) -> f32 {
		self.incoming + self.outgoing
	}
}

/// The throughput between the counts of consecutive samples.
#[derive(Default)]
pub struct ThroughputMeter {
	counted: Option<Traffic>,
	throughput: Throughput,
}

impl ThroughputMeter {
	/// Takes the counts of a new sample, `seconds` after the previous one. The first counts give no throughput, and
	/// neither does a count that fell, as when a device went away.
	pub fn count(&mut self, traffic: Traffic, seconds: f32) {
		if let Some(counted) = self.counted {
			self.throughput = Throughput {
				incoming: per_second(counted.incoming, traffic.incoming, seconds),
				outgoing: per_second(counted.outgoing, traffic.outgoing, seconds),
			};
		}
		self.counted = Some(traffic);
	}

	/// Drops the counts taken, so the next ones, of other devices, are not compared with them; the throughput stays
	/// until the counts after those.
	pub fn restart(&mut self) {
		self.counted = None;
	}

	/// Throughput between the last two samples.
	pub fn throughput(&self) -> Throughput {
		self.throughput
	}
}

fn per_second(before: u64, after: u64, seconds: f32) -> f32 {
	rate(after.saturating_sub(before) as f32, seconds)
}

/// An amount over a whole, as bytes over seconds; 0 when the whole is empty, as before the first sample.
pub fn rate(amount: f32, whole: f32) -> f32 {
	if whole <= 0.0 {
		return 0.0;
	}
	amount / whole
}

#[cfg(test)]
mod tests {
	use super::*;

	fn traffic(incoming: u64, outgoing: u64) -> Traffic {
		Traffic { incoming, outgoing }
	}

	#[test]
	fn first_counts_give_no_throughput() {
		let mut meter = ThroughputMeter::default();

		meter.count(traffic(1000, 2000), 1.0);

		assert_eq!(meter.throughput(), Throughput::default());
	}

	#[test]
	fn throughput_is_the_growth_of_the_counts_per_second() {
		let mut meter = ThroughputMeter::default();
		meter.count(traffic(1000, 2000), 1.0);

		meter.count(traffic(4000, 2500), 2.0);

		assert_eq!(
			meter.throughput(),
			Throughput {
				incoming: 1500.0,
				outgoing: 250.0
			}
		);
	}

	#[test]
	fn counts_after_a_restart_keep_the_throughput() {
		let mut meter = ThroughputMeter::default();
		meter.count(traffic(1000, 2000), 1.0);
		meter.count(traffic(2000, 2500), 1.0);
		let throughput = meter.throughput();

		meter.restart();
		meter.count(traffic(900_000, 900_000), 1.0);

		assert_eq!(meter.throughput(), throughput);
	}

	#[test]
	fn count_that_fell_gives_no_throughput() {
		let mut meter = ThroughputMeter::default();
		meter.count(traffic(5000, 5000), 1.0);

		meter.count(traffic(1000, 6000), 1.0);

		assert_eq!(
			meter.throughput(),
			Throughput {
				incoming: 0.0,
				outgoing: 1000.0
			}
		);
	}
}
