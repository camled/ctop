//! The battery's charge, when the computer has a battery.

use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

use crate::win32;

/// `BatteryFlag` of a computer without a battery.
const NO_BATTERY: u8 = 128;
/// `BatteryFlag` when the system cannot tell.
const UNKNOWN_STATUS: u8 = 255;
/// `BatteryFlag` bit of a battery being charged.
const CHARGING: u8 = 8;
/// `BatteryLifePercent` when the system cannot tell.
const UNKNOWN_PERCENT: u8 = 255;

/// The charge of the battery.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Battery {
	pub percent: u8,
	pub charging: bool,
}

impl Battery {
	/// The charge now; `None` without a battery or when the system cannot tell it.
	pub fn read() -> Option<Self> {
		let mut status = SYSTEM_POWER_STATUS::default();
		// SAFETY: a valid structure for the function to fill.
		win32::check(unsafe { GetSystemPowerStatus(&raw mut status) }).ok()?;
		if matches!(status.BatteryFlag, NO_BATTERY | UNKNOWN_STATUS)
			|| status.BatteryLifePercent == UNKNOWN_PERCENT
		{
			return None;
		}
		Some(Self {
			percent: status.BatteryLifePercent,
			charging: status.BatteryFlag & CHARGING != 0,
		})
	}
}
