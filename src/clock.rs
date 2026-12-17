//! The processors' clock speed, as Windows' `% Processor Performance` counter gives it: each processor's share of its
//! nominal frequency, from the kernel's count of how often it ran in each performance state.

use std::{io, ptr};

use windows_sys::Wdk::System::SystemInformation::SYSTEM_INFORMATION_CLASS;
use windows_sys::Win32::System::Power::{
	CallNtPowerInformation, PROCESSOR_POWER_INFORMATION, ProcessorInformation,
};
use windows_sys::Win32::System::Threading::{ALL_PROCESSOR_GROUPS, GetActiveProcessorCount};

use crate::nt;

/// `SystemProcessorPerformanceDistribution`, which the SDK does not declare.
const PERFORMANCE_DISTRIBUTION: SYSTEM_INFORMATION_CLASS = 100;
/// Offset of the processors' offsets in `SYSTEM_PROCESSOR_PERFORMANCE_DISTRIBUTION`, after the processor count.
const PROCESSOR_OFFSETS: usize = 4;
/// Offset of the state count in `SYSTEM_PROCESSOR_PERFORMANCE_STATE_DISTRIBUTION`, after the processor number.
const STATE_COUNT: usize = 4;
/// Offset of the states in `SYSTEM_PROCESSOR_PERFORMANCE_STATE_DISTRIBUTION`.
const STATES: usize = 8;
/// Size of `SYSTEM_PROCESSOR_PERFORMANCE_HITCOUNT`: the hits as `u64`, then the state's percent of the nominal
/// frequency as `u8`, padded to 8 bytes.
const STATE_SIZE: usize = 16;
const PERCENT_OF_NOMINAL: usize = 8;

/// How often a processor ran in its performance states, counted since the system started.
#[derive(Clone, Copy, Default)]
struct StateHits {
	/// Hits, each weighted by its state's percent of the nominal frequency.
	weighted: u64,
	all: u64,
}

/// A logical processor's nominal frequency and its hits counted up to the last sample.
#[derive(Clone, Copy)]
struct Processor {
	nominal_megahertz: u32,
	hits: StateHits,
}

/// The average clock speed of the processors over the last sampling period.
pub struct ClockMonitor {
	processors: Vec<Processor>,
	/// Words, not bytes, because the structures the kernel writes need 8-byte alignment.
	buffer: Vec<u64>,
	megahertz: Option<f32>,
}

impl ClockMonitor {
	/// Reads each processor's nominal frequency; the first `sample` measures the speed since the system started.
	pub fn new() -> io::Result<Self> {
		// SAFETY: plain query.
		let processors = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) } as usize;
		let mut power = vec![PROCESSOR_POWER_INFORMATION::default(); processors];
		// SAFETY: the output buffer is `power` with its size; the query takes no input.
		let status = unsafe {
			CallNtPowerInformation(
				ProcessorInformation,
				ptr::null(),
				0,
				power.as_mut_ptr().cast(),
				size_of_val(power.as_slice()) as u32,
			)
		};
		nt::check(status, "ProcessorInformation")?;
		Ok(Self {
			processors: power
				.iter()
				.map(|processor| Processor {
					nominal_megahertz: processor.MaxMhz,
					hits: StateHits::default(),
				})
				.collect(),
			buffer: Vec::new(),
			megahertz: None,
		})
	}

	/// Measures the speed since the previous sample.
	pub fn sample(&mut self) -> io::Result<()> {
		nt::query_system_information(
			PERFORMANCE_DISTRIBUTION,
			"SystemProcessorPerformanceDistribution",
			&mut self.buffer,
			0,
		)?;
		let bytes = nt::bytes(&self.buffer);
		let processors = read_u32(bytes, 0) as usize;
		let mut weighted_megahertz = 0.0;
		let mut hits = 0;
		for (index, processor) in self.processors.iter_mut().enumerate().take(processors) {
			let offset = read_u32(bytes, PROCESSOR_OFFSETS + 4 * index) as usize;
			let current = state_hits(bytes, offset);
			let previous = processor.hits;
			weighted_megahertz += current.weighted.saturating_sub(previous.weighted) as f64
				* f64::from(processor.nominal_megahertz);
			hits += current.all.saturating_sub(previous.all);
			processor.hits = current;
		}
		// A virtual machine's processors count no hits.
		self.megahertz = (hits > 0).then(|| (weighted_megahertz / 100.0 / hits as f64) as f32);
		Ok(())
	}

	/// Average clock speed of the processors over the last sampling period, in megahertz; `None` when the system does
	/// not count it.
	pub fn megahertz(&self) -> Option<f32> {
		self.megahertz
	}
}

/// The hits of the processor whose state distribution starts at `offset`.
fn state_hits(bytes: &[u8], offset: usize) -> StateHits {
	let count = read_u32(bytes, offset + STATE_COUNT) as usize;
	let (states, _) = bytes[offset + STATES..][..count * STATE_SIZE].as_chunks::<STATE_SIZE>();
	states.iter().fold(StateHits::default(), |sum, state| {
		let hits = u64::from_ne_bytes(state[..8].try_into().expect("8 bytes"));
		StateHits {
			weighted: sum.weighted + hits * u64::from(state[PERCENT_OF_NOMINAL]),
			all: sum.all + hits,
		}
	})
}

fn read_u32(bytes: &[u8], offset: usize) -> u32 {
	u32::from_ne_bytes(bytes[offset..][..4].try_into().expect("4 bytes"))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn counted_speed_lies_between_a_tenth_and_twice_the_nominal_frequency() {
		let mut clock = ClockMonitor::new().unwrap();
		clock.sample().unwrap();
		std::thread::sleep(std::time::Duration::from_millis(200));

		clock.sample().unwrap();

		let nominal = clock
			.processors
			.iter()
			.map(|processor| processor.nominal_megahertz)
			.max()
			.unwrap() as f32;
		// A virtual machine, as a CI runner can be, counts no speed at all.
		if let Some(megahertz) = clock.megahertz() {
			assert!(
				(nominal * 0.1..nominal * 2.0).contains(&megahertz),
				"{megahertz} MHz"
			);
		}
	}
}
