//! Traffic of the physical disks, from the counters their driver keeps, as Task Manager's disk graphs show it.

use std::os::windows::io::{AsRawHandle, HandleOrInvalid, OwnedHandle};
use std::ptr;

use windows_sys::Win32::Storage::FileSystem::{
	CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, GetLogicalDrives, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::{DISK_PERFORMANCE, IOCTL_DISK_PERFORMANCE};

use crate::traffic::Traffic;
use crate::win32;

/// Physical disk numbers tried; numbers have gaps after a disk is removed, so all of them are tried.
const MAX_DISKS: u32 = 32;

/// The physical disks, opened without any access rights, which is enough to read their counters.
pub struct Disks {
	handles: Vec<OwnedHandle>,
	/// The drive letters in use when the disks were opened; a change means a disk may have come or gone.
	volumes: u32,
}

impl Disks {
	/// Opens the physical disks there are now.
	pub fn open() -> Self {
		let mut disks = Self {
			handles: Vec::new(),
			volumes: drive_letters(),
		};
		disks.open_all();
		disks
	}

	/// Opens the disks again when drive letters came or went, as when a drive is plugged in or removed.
	pub fn follow_changes(&mut self) {
		let volumes = drive_letters();
		if volumes != self.volumes {
			self.volumes = volumes;
			self.open_all();
		}
	}

	/// Bytes read from and written to all disks since the system started.
	pub fn traffic(&self) -> Traffic {
		self.handles
			.iter()
			.filter_map(counters)
			.fold(Traffic::default(), Traffic::add)
	}

	fn open_all(&mut self) {
		self.handles.clear();
		self.handles.extend((0..MAX_DISKS).filter_map(open_disk));
	}
}

fn drive_letters() -> u32 {
	// SAFETY: plain query without arguments.
	unsafe { GetLogicalDrives() }
}

/// The physical disk of the number, or `None` when there is no such disk, which is expected for most numbers.
fn open_disk(number: u32) -> Option<OwnedHandle> {
	let path: Vec<u16> = format!(r"\\.\PhysicalDrive{number}")
		.encode_utf16()
		.chain([0])
		.collect();
	// SAFETY: the path ends with a zero; no access rights are asked, so the disk's data stays out of reach. A failed
	// open gives an invalid handle, which is checked below before the handle is owned.
	let handle = unsafe {
		HandleOrInvalid::from_raw_handle(CreateFileW(
			path.as_ptr(),
			0,
			FILE_SHARE_READ | FILE_SHARE_WRITE,
			ptr::null(),
			OPEN_EXISTING,
			0,
			ptr::null_mut(),
		))
	};
	OwnedHandle::try_from(handle).ok()
}

/// The disk's counts, or `None` when the disk went away after it was opened; the next change of drive letters drops it.
fn counters(disk: &OwnedHandle) -> Option<Traffic> {
	let mut performance = DISK_PERFORMANCE::default();
	let mut returned = 0;
	// SAFETY: the output buffer is `performance` with its size; the query takes no input.
	let succeeded = unsafe {
		DeviceIoControl(
			disk.as_raw_handle(),
			IOCTL_DISK_PERFORMANCE,
			ptr::null(),
			0,
			(&raw mut performance).cast(),
			size_of::<DISK_PERFORMANCE>() as u32,
			&raw mut returned,
			ptr::null_mut(),
		)
	};
	win32::check(succeeded).ok()?;
	Some(Traffic {
		incoming: performance.BytesRead as u64,
		outgoing: performance.BytesWritten as u64,
	})
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn system_disk_has_been_read_since_the_system_started() {
		let disks = Disks::open();

		assert!(disks.traffic().incoming > 0);
	}
}
