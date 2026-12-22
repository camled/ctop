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

/// Bytes free for the user on each fixed drive; removable and network drives are left out, as asking them can wait on
/// slow media or the network.
#[derive(Clone, Copy, Default, Debug)]
pub struct FreeSpace([Option<u64>; DRIVE_LETTERS]);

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
		for (index, bytes) in free.0.iter_mut().enumerate() {
			if self.fixed & (1 << index) != 0 {
				*bytes = free_bytes(root(index));
			}
		}
		free
	}
}

impl FreeSpace {
	/// The fixed drives with their free bytes, by letter.
	pub fn drives(&self) -> impl Iterator<Item = (char, u64)> + '_ {
		self.0
			.iter()
			.enumerate()
			.filter_map(|(index, bytes)| Some((letter(index), (*bytes)?)))
	}

	/// Free bytes of the drive; `None` when it is not a fixed drive.
	pub fn of(&self, drive: char) -> Option<u64> {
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

/// Free bytes of a fixed drive; `None` when the drive cannot tell, as a locked one.
fn free_bytes(root: [u16; 4]) -> Option<u64> {
	let mut free = 0;
	// SAFETY: the root ends with a zero, and the free bytes are the only figure asked.
	win32::check(unsafe {
		GetDiskFreeSpaceExW(
			root.as_ptr(),
			&raw mut free,
			ptr::null_mut(),
			ptr::null_mut(),
		)
	})
	.ok()?;
	Some(free)
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn system_drive_has_free_space() {
		let system = std::env::var("SystemDrive").unwrap();
		let drive = system.chars().next().unwrap();

		let mut drives = FixedDrives::default();

		drives.sample(win32::drive_letters());

		assert!(drives.free_space().of(drive).is_some_and(|free| free > 0));
	}
}
