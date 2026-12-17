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

	/// The effective power mode, as Windows settings name it, once the system has reported it.
	#[expect(non_upper_case_globals, reason = "the modes keep their Win32 names")]
	pub fn mode_name(&self) -> Option<&'static str> {
		match self.mode.load(Ordering::Relaxed) {
			EffectivePowerModeBatterySaver => Some("Battery saver"),
			EffectivePowerModeBetterBattery => Some("Best power efficiency"),
			EffectivePowerModeBalanced => Some("Balanced"),
			EffectivePowerModeHighPerformance => Some("High performance"),
			EffectivePowerModeMaxPerformance => Some("Best performance"),
			EffectivePowerModeGameMode => Some("Game mode"),
			EffectivePowerModeMixedReality => Some("Mixed reality"),
			_ => None,
		}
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
