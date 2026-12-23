//! The local time of day.

use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

/// A time of day, to the minute.
#[derive(Clone, Copy, Default)]
pub struct TimeOfDay {
	pub hour: u16,
	pub minute: u16,
}

impl TimeOfDay {
	/// The local time now.
	pub fn read() -> Self {
		let mut time = SYSTEMTIME::default();
		// SAFETY: a valid structure for the function to fill.
		unsafe { GetLocalTime(&raw mut time) };
		Self {
			hour: time.wHour,
			minute: time.wMinute,
		}
	}
}
