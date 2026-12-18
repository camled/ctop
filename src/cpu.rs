//! Processor load, from the differences between the times the kernel counts for each processor.

use std::io;
use std::mem;

use windows_sys::Wdk::System::SystemInformation::{
	NtQuerySystemInformation, SystemProcessorPerformanceInformation,
};

use crate::nt;

/// One processor group holds at most 64 logical processors, and the information class reports only the caller's group.
pub const MAX_PROCESSORS: usize = 64;

/// `SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION`; times in 100 ns units, `kernel` includes `idle`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ProcessorTimes {
	idle: i64,
	kernel: i64,
	user: i64,
	_dpc: i64,
	_interrupt: i64,
	_interrupt_count: u32,
}

/// Share of a processor's time spent running code, split by mode, each from 0 to 1.
#[derive(Clone, Copy, Default)]
pub struct Load {
	pub user: f32,
	pub kernel: f32,
}

impl Load {
	/// Share of time the processor was busy at all.
	pub fn busy(self) -> f32 {
		self.user + self.kernel
	}
}

/// Units of processor and wall time the kernel counts in a second.
const TICKS_PER_SECOND: f32 = 10_000_000.0;

/// Processor time passed between two samples, in 100 ns units.
#[derive(Clone, Copy, Default)]
struct Elapsed {
	all: i64,
	user: i64,
	kernel: i64,
}

impl Elapsed {
	fn between(before: &ProcessorTimes, after: &ProcessorTimes) -> Self {
		let user = after.user - before.user;
		let kernel_with_idle = after.kernel - before.kernel;
		Self {
			all: user + kernel_with_idle,
			user,
			kernel: kernel_with_idle - (after.idle - before.idle),
		}
	}

	fn add(self, other: Self) -> Self {
		Self {
			all: self.all + other.all,
			user: self.user + other.user,
			kernel: self.kernel + other.kernel,
		}
	}

	fn load(self) -> Load {
		if self.all <= 0 {
			return Load::default();
		}
		let all = self.all as f32;
		Load {
			user: self.user as f32 / all,
			kernel: self.kernel as f32 / all,
		}
	}
}

/// Load of every logical processor and of all of them together over the last sampling period.
pub struct CpuMonitor {
	previous: [ProcessorTimes; MAX_PROCESSORS],
	current: [ProcessorTimes; MAX_PROCESSORS],
	processors: usize,
	cores: [Load; MAX_PROCESSORS],
	total: Load,
	/// Wall time between the last two samples.
	seconds: f32,
}

impl CpuMonitor {
	/// A monitor whose first `sample` measures the load since the system started.
	pub fn new() -> Self {
		Self {
			previous: [ProcessorTimes::default(); MAX_PROCESSORS],
			current: [ProcessorTimes::default(); MAX_PROCESSORS],
			processors: 0,
			cores: [Load::default(); MAX_PROCESSORS],
			total: Load::default(),
			seconds: 0.0,
		}
	}

	/// Measures the load since the previous sample.
	pub fn sample(&mut self) -> io::Result<()> {
		mem::swap(&mut self.previous, &mut self.current);
		let mut length = 0;
		// SAFETY: the buffer is `current`, its size is passed with it, and the kernel writes no more than that.
		let status = unsafe {
			NtQuerySystemInformation(
				SystemProcessorPerformanceInformation,
				self.current.as_mut_ptr().cast(),
				mem::size_of_val(&self.current) as u32,
				&raw mut length,
			)
		};
		nt::check(status, "SystemProcessorPerformanceInformation")?;
		self.processors = length as usize / mem::size_of::<ProcessorTimes>();
		let mut sum = Elapsed::default();
		for ((core, before), after) in self
			.cores
			.iter_mut()
			.zip(&self.previous)
			.zip(&self.current)
			.take(self.processors)
		{
			let elapsed = Elapsed::between(before, after);
			*core = elapsed.load();
			sum = sum.add(elapsed);
		}
		self.total = sum.load();
		self.seconds = sum.all as f32 / self.processors.max(1) as f32 / TICKS_PER_SECOND;
		Ok(())
	}

	/// Load of each logical processor.
	pub fn cores(&self) -> &[Load] {
		&self.cores[..self.processors]
	}

	/// Load of all processors together.
	pub fn total(&self) -> Load {
		self.total
	}

	/// Wall time between the last two samples, in seconds.
	pub fn seconds(&self) -> f32 {
		self.seconds
	}
}
