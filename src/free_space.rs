//! Free space of the fixed drives, by drive letter.

use std::ptr;
use std::time::{Duration, Instant};

use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW};
use windows_sys::Win32::System::WindowsProgramming::DRIVE_FIXED;

use crate::win32;

/// Drive letters there can be, A to Z.
const DRIVE_LETTERS: usize = 26;
/// How long the free space is trusted before it is asked again: it changes slowly in the whole units shown, and asking
/// opens each drive.
const LIFETIME: Duration = Duration::from_secs(5);

/// The space of a drive in bytes, as far as the user may use it.
#[derive(Clone, Copy, Debug)]
pub struct DriveSpace {
	pub free: u64,
	pub size: u64,
}

impl DriveSpace {
	/// Share of the drive that is free, from 0 to 1.
	pub fn free_share(self) -> f32 {
		self.free as f32 / self.size.max(1) as f32
	}
}

/// The space of each fixed drive; removable and network drives are left out, as asking them can wait on slow media or
/// the network.
#[derive(Clone, Copy, Default, Debug)]
pub struct FreeSpace([Option<DriveSpace>; DRIVE_LETTERS]);

/// The fixed drives, found again only when drive letters come or go, with their free space.
#[derive(Default)]
pub struct FixedDrives {
	/// The drive letters in use when the drives were asked, as bits from A at bit 0.
	letters: u32,
	/// Those of them that are fixed drives.
	fixed: u32,
	free: FreeSpace,
	/// When the free space was asked; `None` before the first time.
	asked: Option<Instant>,
}

impl FixedDrives {
	/// Asks the free space again when it is old, and the type of the drives too when the drive letters in use differ
	/// from those asked.
	pub fn sample(&mut self, letters: u32) {
		if letters != self.letters {
			self.letters = letters;
			self.fixed = (0..DRIVE_LETTERS)
				.filter(|&index| letters & (1 << index) != 0 && is_fixed(root(index)))
				.fold(0, |fixed, index| fixed | 1 << index);
			self.asked = None;
		}
		if self.asked.is_none_or(|asked| asked.elapsed() >= LIFETIME) {
			self.free = self.ask_free_space();
			self.asked = Some(Instant::now());
		}
	}

	/// The free space of the fixed drives, at most a few seconds old.
	pub fn free_space(&self) -> &FreeSpace {
		&self.free
	}

	fn ask_free_space(&self) -> FreeSpace {
		let mut free = FreeSpace::default();
		for (index, space) in free.0.iter_mut().enumerate() {
			if self.fixed & (1 << index) != 0 {
				*space = drive_space(root(index));
			}
		}
		free
	}
}

impl FreeSpace {
	/// The fixed drives with their space, by letter.
	pub fn drives(&self) -> impl Iterator<Item = (char, DriveSpace)> + '_ {
		self.0
			.iter()
			.enumerate()
			.filter_map(|(index, space)| Some((letter(index), (*space)?)))
	}

	/// The space of the drive; `None` when it is not a fixed drive.
	pub fn of(&self, drive: char) -> Option<DriveSpace> {
		let index = (drive as usize).checked_sub('A' as usize)?;
		*self.0.get(index)?
	}
}

fn letter(index: usize) -> char {
	char::from(b'A' + index as u8)
}

/// The root of the drive, as `C:\`, ending with a zero.
fn root(index: usize) -> [u16; 4] {
	[letter(index) as u16, u16::from(b':'), u16::from(b'\\'), 0]
}

fn is_fixed(root: [u16; 4]) -> bool {
	// SAFETY: the root ends with a zero.
	unsafe { GetDriveTypeW(root.as_ptr()) == DRIVE_FIXED }
}

/// The space of a fixed drive; `None` when the drive cannot tell, as a locked one.
fn drive_space(root: [u16; 4]) -> Option<DriveSpace> {
	let mut space = DriveSpace { free: 0, size: 0 };
	// SAFETY: the root ends with a zero, and the function fills the two figures asked.
	win32::check(unsafe {
		GetDiskFreeSpaceExW(
			root.as_ptr(),
			&raw mut space.free,
			&raw mut space.size,
			ptr::null_mut(),
		)
	})
	.ok()?;
	Some(space)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn system_drive_has_free_space_within_its_size() {
		let system = std::env::var("SystemDrive").unwrap();
		let drive = system.chars().next().unwrap();

		let mut drives = FixedDrives::default();

		drives.sample(win32::drive_letters());

		let space = drives.free_space().of(drive).unwrap();
		assert!(space.free > 0 && space.free < space.size);
	}
}
