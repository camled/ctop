//! Traffic of the physical disks, from the counters their driver keeps, as Task Manager's disk graphs show it.

use windows_sys::Win32::System::Ioctl::{DISK_PERFORMANCE, IOCTL_DISK_PERFORMANCE};

use crate::device::Device;
use crate::traffic::Traffic;
use crate::win32;

/// Physical disk numbers tried; numbers have gaps after a disk is removed, so all of them are tried.
const MAX_DISKS: u32 = 32;
/// Access rights that keep the data of a disk out of reach and still let its counters be read.
const NO_ACCESS: u32 = 0;

/// The physical disks, opened without any access rights, which is enough to read their counters.
pub struct Disks {
	disks: Vec<Device>,
	/// The drive letters in use when the disks were opened; a change means a disk may have come or gone.
	volumes: u32,
}

impl Disks {
	/// Opens the physical disks there are now.
	pub fn open() -> Self {
		let mut disks = Self {
			disks: Vec::new(),
			volumes: win32::drive_letters(),
		};
		disks.open_all();
		disks
	}

	/// Opens the disks again when the drive letters in use differ from those when they were opened, as when a drive is
	/// plugged in or removed.
	pub fn follow_changes(&mut self, volumes: u32) {
		if volumes != self.volumes {
			self.volumes = volumes;
			self.open_all();
		}
	}

	/// Bytes read from and written to all disks since the system started.
	pub fn traffic(&self) -> Traffic {
		self.disks
			.iter()
			.filter_map(counters)
			.fold(Traffic::default(), Traffic::add)
	}

	fn open_all(&mut self) {
		self.disks.clear();
		self.disks.extend((0..MAX_DISKS).filter_map(open_disk));
	}
}

/// The physical disk of the number, or `None` when there is no such disk, which is expected for most numbers.
fn open_disk(number: u32) -> Option<Device> {
	let path: Vec<u16> = format!(r"\\.\PhysicalDrive{number}")
		.encode_utf16()
		.chain([0])
		.collect();
	Device::open(&path, NO_ACCESS)
}

/// The disk's counts, or `None` when the disk went away after it was opened; the next change of drive letters drops it.
fn counters(disk: &Device) -> Option<Traffic> {
	let mut performance = DISK_PERFORMANCE::default();
	// SAFETY: the counters are made of integers, valid with any bytes.
	unsafe { disk.query(IOCTL_DISK_PERFORMANCE, &mut performance) }?;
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
