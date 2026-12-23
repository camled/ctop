//! Use of physical memory.

use std::io;

use windows_sys::Wdk::System::SystemInformation::{
	NtQuerySystemInformation, SYSTEM_INFORMATION_CLASS,
};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

use crate::nt;
use crate::win32;

/// `SystemMemoryListInformation`, which windows-sys lacks.
const SYSTEM_MEMORY_LIST_INFORMATION: SYSTEM_INFORMATION_CLASS = 80;
/// Bytes in a page on every processor Windows runs on.
const PAGE_SIZE: u64 = 4096;

/// `SYSTEM_MEMORY_LIST_INFORMATION`: pages on each list of the memory manager.
#[repr(C)]
#[derive(Default)]
struct MemoryLists {
	_zeroed: usize,
	_free: usize,
	_modified: usize,
	_modified_no_write: usize,
	_bad: usize,
	/// Pages that keep their content until something else needs them, by priority.
	standby: [usize; 8],
	_repurposed: [usize; 8],
	_modified_page_file: usize,
}

/// Memory use in bytes.
#[derive(Clone, Copy, Default)]
pub struct Memory {
	pub used: u64,
	/// Files and programs kept in case they are needed again; free for any program that asks for memory, so not used.
	pub cached: u64,
	pub total: u64,
}

impl Memory {
	/// Reads the current memory use.
	pub fn read() -> io::Result<Self> {
		let mut status = MEMORYSTATUSEX {
			dwLength: size_of::<MEMORYSTATUSEX>() as u32,
			..Default::default()
		};
		// SAFETY: `status` is a valid structure with its size set, as the function requires.
		win32::check(unsafe { GlobalMemoryStatusEx(&raw mut status) })?;
		Ok(Self {
			used: status.ullTotalPhys - status.ullAvailPhys,
			cached: read_cached()?,
			total: status.ullTotalPhys,
		})
	}

	/// Share of physical memory in use, from 0 to 1.
	pub fn used_share(self) -> f32 {
		self.share(self.used)
	}

	/// Share of physical memory that holds anything, in use or cached, from 0 to 1.
	pub fn filled_share(self) -> f32 {
		self.share(self.used + self.cached)
	}

	fn share(self, bytes: u64) -> f32 {
		bytes as f32 / self.total.max(1) as f32
	}
}

fn read_cached() -> io::Result<u64> {
	let mut lists = MemoryLists::default();
	let mut length = 0;
	// SAFETY: the buffer is `lists`, its size is passed with it, and the kernel writes no more than that.
	let status = unsafe {
		NtQuerySystemInformation(
			SYSTEM_MEMORY_LIST_INFORMATION,
			(&raw mut lists).cast(),
			size_of::<MemoryLists>() as u32,
			&raw mut length,
		)
	};
	nt::check(status, "SystemMemoryListInformation")?;
	Ok(lists.standby.iter().sum::<usize>() as u64 * PAGE_SIZE)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn used_and_cached_memory_fit_in_the_whole() {
		// The two are read one after the other, so pages can move between them meanwhile.
		const DRIFT: u64 = 256 << 20;

		let memory = Memory::read().unwrap();

		assert!(memory.cached > 0);
		assert!(memory.used + memory.cached <= memory.total + DRIFT);
	}
}
