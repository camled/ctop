//! Use of physical memory.

use std::io;

use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

use crate::win32;

/// Memory use in bytes.
#[derive(Clone, Copy, Default)]
pub struct Memory {
	pub used: u64,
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
			total: status.ullTotalPhys,
		})
	}

	/// Share of physical memory in use, from 0 to 1.
	pub fn used_share(self) -> f32 {
		self.used as f32 / self.total.max(1) as f32
	}
}
