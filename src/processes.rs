//! Processes, all read with one system call per sample, without opening any of them.

use std::cmp::Ordering;
use std::io;
use std::mem::offset_of;

use windows_sys::Wdk::System::SystemInformation::SystemProcessInformation;

use crate::nt::{self, UnicodeString};
use crate::traffic::rate;

/// The process list can grow between asking for its size and reading it, so the buffer gets this many bytes more.
const SNAPSHOT_SLACK: usize = 16 * 1024;

/// The idle process stands for the processors' free time: it counts towards the time of all processors, but the CPU
/// load already shows it, so it is not listed.
const IDLE_PROCESS_ID: usize = 0;
/// No process.
const NONE: u32 = u32::MAX;

/// The beginning of `SYSTEM_PROCESS_INFORMATION`, as far as the fields read here.
#[repr(C)]
struct ProcessEntry {
	next_entry_offset: u32,
	number_of_threads: u32,
	working_set_private_size: i64,
	_hard_fault_count: u32,
	_number_of_threads_high_watermark: u32,
	_cycle_time: u64,
	create_time: i64,
	user_time: i64,
	kernel_time: i64,
	image_name: UnicodeString,
	_base_priority: i32,
	unique_process_id: usize,
	inherited_from_unique_process_id: usize,
	_handle_count: u32,
	_session_id: u32,
	_unique_process_key: usize,
	_peak_virtual_size: usize,
	_virtual_size: usize,
	_page_fault_count: u32,
	_peak_working_set_size: usize,
	_working_set_size: usize,
	_quota_peak_paged_pool_usage: usize,
	_quota_paged_pool_usage: usize,
	_quota_peak_non_paged_pool_usage: usize,
	_quota_non_paged_pool_usage: usize,
	_pagefile_usage: usize,
	_peak_pagefile_usage: usize,
	_private_page_count: usize,
	_read_operation_count: i64,
	_write_operation_count: i64,
	_other_operation_count: i64,
	read_transfer_count: i64,
	write_transfer_count: i64,
}

// The structure is declared here, not taken from the SDK, so its offsets are checked against the documented layout.
const _: () = assert!(offset_of!(ProcessEntry, unique_process_id) == 80);
const _: () = assert!(offset_of!(ProcessEntry, read_transfer_count) == 232);

/// Order of the process list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SortKey {
	Cpu,
	Memory,
	Disk,
}

impl SortKey {
	/// The busiest first by this key, then by another reading, so the order of a busy list stays steady.
	pub fn order(self) -> fn(&Process, &Process) -> Ordering {
		match self {
			Self::Cpu => {
				|a, b| (b.used.cpu.total_cmp(&a.used.cpu)).then(b.used.memory.cmp(&a.used.memory))
			}
			Self::Memory => {
				|a, b| (b.used.memory.cmp(&a.used.memory)).then(b.used.cpu.total_cmp(&a.used.cpu))
			}
			Self::Disk => {
				|a, b| (b.used.disk.total_cmp(&a.used.disk)).then(b.used.cpu.total_cmp(&a.used.cpu))
			}
		}
	}
}

/// What tells a process apart: its id with its creation time, because the system reuses the ids of ended processes.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ProcessKey {
	pub id: u32,
	created: i64,
}

/// What a process used in a sample.
#[derive(Clone, Copy, Debug)]
pub struct Used {
	/// Share of all processors' time since the previous sample, from 0 to 1, as Task Manager shows it.
	pub cpu: f32,
	/// Private working set in bytes, the memory Task Manager shows.
	pub memory: u64,
	/// Bytes read and written per second since the previous sample, from files and devices, the cache included.
	pub disk: f32,
}

/// One process in the last sample.
#[derive(Clone, Debug)]
pub struct Process {
	pub key: ProcessKey,
	pub used: Used,
	/// What the process used in the sample before, to tell which way its use went; `None` for a process new in this
	/// sample.
	pub earlier: Option<Used>,
	pub threads: u32,
	/// Id of the process that started it, which may have ended and given its id to another process since.
	parent_id: u32,
	/// Byte offset of the image name in the snapshot and its length in UTF-16 units.
	name: (usize, usize),
}

/// What a process used up to a sample.
#[derive(Clone, Copy)]
struct Usage {
	key: ProcessKey,
	/// Index of the process in the sample; `NONE` for the idle process, which is not listed.
	index: u32,
	processor_time: i64,
	transferred: i64,
}

/// Processes of the last sample, with their load since the one before; processes first seen in a sample have no load
/// until the next one.
#[derive(Default)]
pub struct ProcessTable {
	/// Words, not bytes, because the entries the kernel writes need 8-byte alignment.
	snapshot: Vec<u64>,
	processes: Vec<Process>,
	/// The processes of the sample before, which `latest_usage` indexes until the new sample is complete.
	earlier_processes: Vec<Process>,
	/// Usage in the last sample, sorted by process id.
	latest_usage: Vec<Usage>,
	/// Usage being collected in a sample, to replace `latest_usage` when it is complete.
	new_usage: Vec<Usage>,
}

impl ProcessTable {
	/// Reads all processes and their load over the `seconds` since the previous sample.
	pub fn sample(&mut self, seconds: f32) -> io::Result<()> {
		nt::query_system_information(
			SystemProcessInformation,
			"SystemProcessInformation",
			&mut self.snapshot,
			SNAPSHOT_SLACK,
		)?;
		std::mem::swap(&mut self.processes, &mut self.earlier_processes);
		self.processes.clear();
		self.new_usage.clear();
		let base = self.snapshot.as_ptr().cast::<u8>();
		let mut offset = 0;
		// Measured from the same snapshot as each process's time, so no process gets more than all of it.
		let mut processor_time = 0;
		loop {
			// SAFETY: the kernel filled the snapshot with a chain of entries, each starting at an 8-byte aligned
			// offset given by the one before, and the chain ends with an offset of 0.
			let entry = unsafe { &*base.add(offset).cast::<ProcessEntry>() };
			processor_time += self.add(entry, seconds);
			if entry.next_entry_offset == 0 {
				break;
			}
			offset += entry.next_entry_offset as usize;
		}
		let whole = processor_time as f32;
		for process in &mut self.processes {
			process.used.cpu = rate(process.used.cpu, whole);
		}
		self.new_usage.sort_unstable_by_key(|usage| usage.key.id);
		std::mem::swap(&mut self.latest_usage, &mut self.new_usage);
		Ok(())
	}

	/// Number of processes in the last sample.
	pub fn count(&self) -> usize {
		self.processes.len()
	}

	/// The processes of the last sample, in no particular order.
	pub fn all(&self) -> &[Process] {
		&self.processes
	}

	/// Threads of all processes of the last sample.
	pub fn thread_count(&self) -> u32 {
		self.processes.iter().map(|process| process.threads).sum()
	}

	/// The process at the index in `all`.
	pub fn at(&self, index: u32) -> &Process {
		&self.processes[index as usize]
	}

	/// Whether the process was there in the last sample.
	pub fn is_running(&self, key: ProcessKey) -> bool {
		self.latest(key).is_some()
	}

	/// Image name of a process of the last sample, without the `.exe` every program has.
	pub fn name(&self, process: &Process) -> impl Iterator<Item = char> + Clone {
		let (start, length) = process.name;
		// SAFETY: the offset and length point at 2-byte aligned UTF-16 text inside the snapshot, which stays unchanged
		// until the next sample replaces `processes` too.
		let units = unsafe {
			std::slice::from_raw_parts(
				self.snapshot.as_ptr().cast::<u8>().add(start).cast::<u16>(),
				length,
			)
		};
		char::decode_utf16(without_executable_extension(units).iter().copied())
			.map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER))
	}

	/// Index of the process that started the process at `index`, when it still runs: one started later only took over
	/// its id.
	pub fn parent(&self, index: u32) -> Option<u32> {
		let process = self.at(index);
		let found = self
			.latest_usage
			.binary_search_by_key(&process.parent_id, |usage| usage.key.id)
			.ok()?;
		let parent = self.latest_usage[found];
		(parent.index != NONE && parent.key.created < process.key.created).then_some(parent.index)
	}

	/// Lists the process, unless it is the idle one, and returns the processor time it used since the previous sample,
	/// which is its `cpu` until `sample` divides it by the time of all processes.
	fn add(&mut self, entry: &ProcessEntry, seconds: f32) -> i64 {
		let usage = Usage {
			key: ProcessKey {
				id: entry.unique_process_id as u32,
				created: entry.create_time,
			},
			index: if entry.unique_process_id == IDLE_PROCESS_ID {
				NONE
			} else {
				self.processes.len() as u32
			},
			processor_time: entry.user_time + entry.kernel_time,
			transferred: entry.read_transfer_count + entry.write_transfer_count,
		};
		self.new_usage.push(usage);
		let latest = self.latest(usage.key);
		let previous = latest.unwrap_or(usage);
		let used = usage.processor_time - previous.processor_time;
		if entry.unique_process_id == IDLE_PROCESS_ID {
			return used;
		}
		// SAFETY: the name points into the snapshot the entry comes from.
		let name = unsafe { entry.image_name.units() };
		self.processes.push(Process {
			key: usage.key,
			used: Used {
				cpu: used as f32,
				memory: entry.working_set_private_size as u64,
				disk: rate((usage.transferred - previous.transferred) as f32, seconds),
			},
			earlier: latest
				.and_then(|latest| self.earlier_processes.get(latest.index as usize))
				.map(|earlier| earlier.used),
			threads: entry.number_of_threads,
			parent_id: entry.inherited_from_unique_process_id as u32,
			name: self.location(name),
		});
		used
	}

	/// Where text inside the snapshot is, as kept in `Process::name`.
	fn location(&self, text: &[u16]) -> (usize, usize) {
		if text.is_empty() {
			return (0, 0);
		}
		(
			text.as_ptr() as usize - self.snapshot.as_ptr() as usize,
			text.len(),
		)
	}

	fn latest(&self, key: ProcessKey) -> Option<Usage> {
		usage_of(&self.latest_usage, key)
	}
}

/// The usage of the process among usages sorted by process id.
fn usage_of(usages: &[Usage], key: ProcessKey) -> Option<Usage> {
	let index = usages
		.binary_search_by_key(&key.id, |usage| usage.key.id)
		.ok()?;
	Some(usages[index]).filter(|usage| usage.key == key)
}

fn without_executable_extension(name: &[u16]) -> &[u16] {
	match name.split_last_chunk::<4>() {
		Some((stem, extension))
			if extension
				.iter()
				.map(|&unit| u8::try_from(unit).map_or(0, |byte| byte.to_ascii_lowercase()))
				.eq(*b".exe") =>
		{
			stem
		}
		_ => name,
	}
}

#[cfg(test)]
mod tests {
	use windows_sys::Win32::System::Threading::{
		GetCurrentProcess, GetProcessIoCounters, IO_COUNTERS,
	};

	use super::*;

	fn own_io_counters() -> IO_COUNTERS {
		let mut counters = IO_COUNTERS::default();
		// SAFETY: the pseudo-handle of the own process and a valid structure for the function to fill.
		let read = unsafe { GetProcessIoCounters(GetCurrentProcess(), &raw mut counters) };
		assert_ne!(read, 0);
		counters
	}

	#[test]
	fn shares_of_all_processes_add_up_to_at_most_the_whole() {
		let mut table = ProcessTable::default();
		table.sample(0.0).unwrap();
		let start = std::time::Instant::now();
		while start.elapsed() < std::time::Duration::from_millis(50) {}

		table.sample(0.05).unwrap();

		let sum: f32 = table.processes.iter().map(|process| process.used.cpu).sum();
		assert!(sum > 0.0 && sum <= 1.0001, "{sum}");
	}

	#[test]
	fn own_process_transfers_lie_between_its_io_counters_read_before_and_after() {
		let mut table = ProcessTable::default();
		let before = own_io_counters();
		table.sample(0.0).unwrap();
		let after = own_io_counters();
		let id = std::process::id();

		let usage = table
			.latest_usage
			.iter()
			.find(|usage| usage.key.id == id)
			.unwrap();

		let transferred = |counters: IO_COUNTERS| {
			(counters.ReadTransferCount + counters.WriteTransferCount).cast_signed()
		};
		assert!((transferred(before)..=transferred(after)).contains(&usage.transferred));
	}
}
