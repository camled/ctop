//! Processes, all read with one system call per sample, without opening any of them.

use std::cmp::Ordering;
use std::io;
use std::mem::{self, offset_of};
use std::ops::Range;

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
	/// When the process was created, in 100-nanosecond intervals since 1601, as `GetProcessTimes` gives it.
	pub created: i64,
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
	/// Whether the process ended since the sample before, which lists it once more with what it used then.
	pub ended: bool,
	/// Id of the process that started it, which may have ended and given its id to another process since.
	parent_id: u32,
	/// Where the image name is in the names of the sample, in UTF-16 units.
	name: Range<usize>,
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

/// Processes of the last sample, with their load since the one before; the first sample has nothing to compare with, so
/// its processes have no load.
#[derive(Default)]
pub struct ProcessTable {
	/// Words, not bytes, because the entries the kernel writes need 8-byte alignment.
	snapshot: Vec<u64>,
	/// The processes of the last sample, the running ones first, then those that ended since the sample before.
	processes: Vec<Process>,
	/// How many of `processes` run.
	running: usize,
	/// The processes of the sample before, which `latest_usage` indexes until the new sample is complete.
	earlier_processes: Vec<Process>,
	/// Image names of the processes, without the `.exe` every program has, copied out of the snapshot, so the names
	/// of processes that ended outlive the snapshot they came in.
	names: Vec<u16>,
	/// The names of the sample before, which `earlier_processes` point into.
	earlier_names: Vec<u16>,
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
		mem::swap(&mut self.processes, &mut self.earlier_processes);
		mem::swap(&mut self.names, &mut self.earlier_names);
		self.processes.clear();
		self.names.clear();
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
		self.running = self.processes.len();
		self.add_ended();
		mem::swap(&mut self.latest_usage, &mut self.new_usage);
		Ok(())
	}

	/// Number of processes running in the last sample.
	pub fn count(&self) -> usize {
		self.running
	}

	/// The processes of the last sample, in no particular order, with those that ended since the sample before.
	pub fn all(&self) -> &[Process] {
		&self.processes
	}

	/// Threads of all processes running in the last sample.
	pub fn thread_count(&self) -> u32 {
		self.processes[..self.running]
			.iter()
			.map(|process| process.threads)
			.sum()
	}

	/// The process at the index in `all`.
	pub fn at(&self, index: u32) -> &Process {
		&self.processes[index as usize]
	}

	/// The process, when the last sample lists it: running, or ended since the sample before.
	pub fn find(&self, key: ProcessKey) -> Option<&Process> {
		match self.latest(key) {
			Some(usage) if usage.index != NONE => Some(self.at(usage.index)),
			Some(_) => None,
			None => self.processes[self.running..]
				.iter()
				.find(|process| process.key == key),
		}
	}

	/// Image name of a process of the last sample, without the `.exe` every program has.
	pub fn name(&self, process: &Process) -> impl Iterator<Item = char> + Clone {
		char::decode_utf16(self.names[process.name.clone()].iter().copied())
			.map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER))
	}

	/// Index of the process that started the process at `index`, when it is listed, running or ended since the sample
	/// before: one started later only took over its id.
	pub fn parent(&self, index: u32) -> Option<u32> {
		let process = self.at(index);
		self.running_parent(process)
			.or_else(|| self.ended_parent(process))
	}

	fn running_parent(&self, process: &Process) -> Option<u32> {
		let found = self
			.latest_usage
			.binary_search_by_key(&process.parent_id, |usage| usage.key.id)
			.ok()?;
		let parent = self.latest_usage[found];
		(parent.index != NONE && parent.key.created < process.key.created).then_some(parent.index)
	}

	/// The parent among the processes that ended since the sample before, which are few.
	fn ended_parent(&self, process: &Process) -> Option<u32> {
		let found = self.processes[self.running..].iter().position(|ended| {
			ended.key.id == process.parent_id && ended.key.created < process.key.created
		})?;
		Some((self.running + found) as u32)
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
		let previous = latest.unwrap_or_else(|| self.usage_before_first_seen(usage));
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
			ended: false,
			parent_id: entry.inherited_from_unique_process_id as u32,
			name: copy_name(&mut self.names, without_executable_extension(name)),
		});
		used
	}

	/// What a process missing from the sample before had used by then: nothing, because it started later, but in the first
	/// sample, which has none before it, as much as now, so its whole past does not count as load.
	fn usage_before_first_seen(&self, usage: Usage) -> Usage {
		if self.latest_usage.is_empty() {
			return usage;
		}
		Usage {
			processor_time: 0,
			transferred: 0,
			..usage
		}
	}

	/// Lists once more the processes of the sample before that ended since, with what they used then.
	fn add_ended(&mut self) {
		for earlier in &self.earlier_processes {
			let running = usage_of(&self.new_usage, earlier.key).is_some();
			if !running && !earlier.ended {
				let name = &self.earlier_names[earlier.name.clone()];
				self.processes.push(Process {
					earlier: Some(earlier.used),
					ended: true,
					name: copy_name(&mut self.names, name),
					..earlier.clone()
				});
			}
		}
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

/// Appends a name to the names of a sample and returns where it is.
fn copy_name(names: &mut Vec<u16>, name: &[u16]) -> Range<usize> {
	let start = names.len();
	names.extend_from_slice(name);
	start..names.len()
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
	use std::io::Read;
	use std::os::windows::io::AsRawHandle;
	use std::process::{Child, Command, Stdio};

	use windows_sys::Win32::Foundation::FILETIME;
	use windows_sys::Win32::System::Threading::{
		GetCurrentProcess, GetProcessIoCounters, GetProcessTimes, IO_COUNTERS,
	};

	use super::*;

	fn own_io_counters() -> IO_COUNTERS {
		let mut counters = IO_COUNTERS::default();
		// SAFETY: the pseudo-handle of the own process and a valid structure for the function to fill.
		let read = unsafe { GetProcessIoCounters(GetCurrentProcess(), &raw mut counters) };
		assert_ne!(read, 0);
		counters
	}

	fn processor_time(process: &Child) -> u32 {
		let [mut created, mut ended, mut kernel, mut user] = [FILETIME::default(); 4];
		// SAFETY: the handle is open as long as `process`, and the function fills four valid structures.
		let read = unsafe {
			GetProcessTimes(
				process.as_raw_handle(),
				&raw mut created,
				&raw mut ended,
				&raw mut kernel,
				&raw mut user,
			)
		};
		assert_ne!(read, 0);
		kernel.dwLowDateTime + user.dwLowDateTime
	}

	/// Kills the process and samples until it no longer runs, because the system still lists it for a moment after.
	fn sample_past_the_end_of(process: &mut Child, table: &mut ProcessTable) {
		process.kill().unwrap();
		process.wait().unwrap();
		while {
			table.sample(0.0).unwrap();
			table.processes[..table.running]
				.iter()
				.any(|running| running.key.id == process.id())
		} {}
	}

	#[test]
	fn ended_process_is_listed_once_more_then_dropped() {
		let mut child = Command::new("cmd.exe")
			.stdin(Stdio::piped())
			.stdout(Stdio::null())
			.spawn()
			.unwrap();
		let id = child.id();
		let ended = |table: &ProcessTable| {
			table
				.all()
				.iter()
				.find(|process| process.key.id == id)
				.map(|process| process.ended)
		};
		let mut table = ProcessTable::default();
		table.sample(0.0).unwrap();
		assert_eq!(ended(&table), Some(false));

		sample_past_the_end_of(&mut child, &mut table);
		assert_eq!(ended(&table), Some(true));
		assert!(table.count() < table.all().len());

		table.sample(0.0).unwrap();
		assert_eq!(ended(&table), None);
	}

	#[test]
	fn child_of_an_ended_process_stays_under_it() {
		let mut parent = Command::new("cmd.exe")
			.args(["/c", "cmd.exe"])
			.stdin(Stdio::piped())
			.stdout(Stdio::piped())
			.spawn()
			.unwrap();
		let parent_id = parent.id();
		// The child reads it too, and ends by itself when it closes at the end of the test.
		let _input = parent.stdin.take();
		// Only the child prints anything, so once it does, it runs.
		(parent.stdout.as_mut().unwrap())
			.read_exact(&mut [0])
			.unwrap();
		let mut table = ProcessTable::default();
		table.sample(0.0).unwrap();

		sample_past_the_end_of(&mut parent, &mut table);

		let child = (table.all().iter())
			.position(|process| process.parent_id == parent_id)
			.unwrap();
		let ended_parent = &table.all()[table.parent(child as u32).unwrap() as usize];
		assert_eq!(ended_parent.key.id, parent_id);
		assert!(ended_parent.ended);
	}

	#[test]
	fn processes_of_the_first_sample_have_no_load() {
		let mut table = ProcessTable::default();

		table.sample(1.0).unwrap();

		assert!(
			table
				.all()
				.iter()
				.all(|process| process.used.cpu == 0.0 && process.used.disk == 0.0)
		);
	}

	#[test]
	fn process_started_since_the_sample_before_has_the_load_since_its_start() {
		let mut table = ProcessTable::default();
		table.sample(0.0).unwrap();
		let mut child = Command::new("cmd.exe")
			.args(["/c", "for /l %i in (0,0,1) do @rem"])
			.spawn()
			.unwrap();
		while processor_time(&child) == 0 {}

		table.sample(1.0).unwrap();

		child.kill().unwrap();
		child.wait().unwrap();
		let started = table
			.all()
			.iter()
			.find(|process| process.key.id == child.id())
			.unwrap();
		assert!(started.used.cpu > 0.0);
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
