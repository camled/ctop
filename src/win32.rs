//! Results of Win32 functions turned into `io::Result`, and handles of processes.

use std::io;
use std::os::windows::io::{HandleOrNull, OwnedHandle};

use windows_sys::Win32::Foundation::{ERROR_SUCCESS, WIN32_ERROR};
use windows_sys::Win32::Storage::FileSystem::GetLogicalDrives;
use windows_sys::Win32::System::Threading::{
	OpenProcess, PROCESS_ACCESS_RIGHTS, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::core::BOOL;

/// Fails with the thread's last error when a function that reports success as a nonzero `BOOL` returned zero.
pub fn check(result: BOOL) -> io::Result<()> {
	if result == 0 {
		return Err(io::Error::last_os_error());
	}
	Ok(())
}

/// Fails with the error a function returned instead of success.
pub fn check_error(error: WIN32_ERROR) -> io::Result<()> {
	if error != ERROR_SUCCESS {
		return Err(io::Error::from_raw_os_error(error.cast_signed()));
	}
	Ok(())
}

/// The drive letters in use, as bits from A at bit 0.
pub fn drive_letters() -> u32 {
	// SAFETY: plain query without arguments.
	unsafe { GetLogicalDrives() }
}

/// Opens a process for limited queries; `None` when the system refuses, as for some protected processes.
pub fn open_process(id: u32) -> Option<OwnedHandle> {
	open_process_for(id, PROCESS_QUERY_LIMITED_INFORMATION).ok()
}

/// Opens a process with the access rights; fails when the system refuses them, as for processes of other users.
pub fn open_process_for(id: u32, access: PROCESS_ACCESS_RIGHTS) -> io::Result<OwnedHandle> {
	// SAFETY: plain open of a process; a failed open gives a null handle, which is checked before the handle is owned.
	let process = unsafe { HandleOrNull::from_raw_handle(OpenProcess(access, 0, id)) };
	OwnedHandle::try_from(process).map_err(|_| io::Error::last_os_error())
}
