//! The effective power mode, which the system reports when it changes.

use std::ffi::c_void;
use std::io;
use std::ptr;
use std::sync::atomic::{AtomicI32, Ordering};

use windows_sys::Win32::System::Power::{
	EFFECTIVE_POWER_MODE, EFFECTIVE_POWER_MODE_V2, EffectivePowerModeBalanced,
	EffectivePowerModeBatterySaver, EffectivePowerModeBetterBattery, EffectivePowerModeGameMode,
	EffectivePowerModeHighPerformance, EffectivePowerModeMaxPerformance,
	EffectivePowerModeMixedReality, PowerRegisterForEffectivePowerModeNotifications,
	PowerUnregisterFromEffectivePowerModeNotifications,
};

/// Marks a mode the system has not reported yet.
const MODE_UNKNOWN: EFFECTIVE_POWER_MODE = -1;

/// The effective power mode: the power mode setting, as the plan, the battery, a game or a headset change it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PowerMode {
	BatterySaver,
	BestPowerEfficiency,
	Balanced,
	/// The classic High performance plan, which keeps the processor at full clock even when idle.
	HighPerformance,
	BestPerformance,
	GameMode,
	MixedReality,
}

impl PowerMode {
	/// The mode the system reported; `None` for one not reported yet or unknown to this program.
	#[expect(non_upper_case_globals, reason = "the modes keep their Win32 names")]
	fn reported(mode: EFFECTIVE_POWER_MODE) -> Option<Self> {
		Some(match mode {
			EffectivePowerModeBatterySaver => Self::BatterySaver,
			EffectivePowerModeBetterBattery => Self::BestPowerEfficiency,
			EffectivePowerModeBalanced => Self::Balanced,
			EffectivePowerModeHighPerformance => Self::HighPerformance,
			EffectivePowerModeMaxPerformance => Self::BestPerformance,
			EffectivePowerModeGameMode => Self::GameMode,
			EffectivePowerModeMixedReality => Self::MixedReality,
			_ => return None,
		})
	}

	/// The mode's name, as Windows settings give it.
	pub fn name(self) -> &'static str {
		match self {
			Self::BatterySaver => "Battery saver",
			Self::BestPowerEfficiency => "Best power efficiency",
			Self::Balanced => "Balanced",
			Self::HighPerformance => "High performance",
			Self::BestPerformance => "Best performance",
			Self::GameMode => "Game mode",
			Self::MixedReality => "Mixed reality",
		}
	}
}

/// The power mode, kept up to date by system notifications.
pub struct PowerWatch {
	/// Written by the system's callback on its thread, read on the main one.
	mode: Box<AtomicI32>,
	registration: *mut c_void,
}

impl PowerWatch {
	/// Subscribes to changes of the power mode; the system reports the current one at once.
	pub fn start() -> io::Result<Self> {
		let mut watch = Self {
			mode: Box::new(AtomicI32::new(MODE_UNKNOWN)),
			registration: ptr::null_mut(),
		};
		// SAFETY: the mode is boxed, so it keeps its address, and lives until `drop` unregisters the callback.
		let result = unsafe {
			PowerRegisterForEffectivePowerModeNotifications(
				EFFECTIVE_POWER_MODE_V2,
				Some(on_mode_changed),
				ptr::from_ref(watch.mode.as_ref()).cast(),
				&raw mut watch.registration,
			)
		};
		if result < 0 {
			return Err(io::Error::from_raw_os_error(result));
		}
		Ok(watch)
	}

	/// The effective power mode, once the system has reported it.
	pub fn mode(&self) -> Option<PowerMode> {
		PowerMode::reported(self.mode.load(Ordering::Relaxed))
	}
}

impl Drop for PowerWatch {
	fn drop(&mut self) {
		// SAFETY: the handle comes from the registration in `start`; after this no callback touches the mode.
		unsafe { PowerUnregisterFromEffectivePowerModeNotifications(self.registration) };
	}
}

unsafe extern "system" fn on_mode_changed(mode: EFFECTIVE_POWER_MODE, context: *const c_void) {
	// SAFETY: the context is the boxed mode, alive while the callback is registered.
	let current = unsafe { &*context.cast::<AtomicI32>() };
	current.store(mode, Ordering::Relaxed);
}
