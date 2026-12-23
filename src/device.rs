//! Devices opened by their path and asked with control codes.

use std::os::windows::io::{AsRawHandle, HandleOrInvalid, OwnedHandle};
use std::ptr;

use windows_sys::Win32::Storage::FileSystem::{
	CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::DeviceIoControl;

use crate::win32;

/// A device open for queries.
pub struct Device(OwnedHandle);

impl Device {
	/// Opens the device of the zero-terminated path with the access rights; `None` when there is no such device or the
	/// system refuses the rights.
	pub fn open(path: &[u16], access: u32) -> Option<Self> {
		assert_eq!(path.last(), Some(&0), "the path ends with a zero");
		// SAFETY: the path ends with a zero. A failed open gives an invalid handle, which is checked below before the
		// handle is owned.
		let handle = unsafe {
			HandleOrInvalid::from_raw_handle(CreateFileW(
				path.as_ptr(),
				access,
				FILE_SHARE_READ | FILE_SHARE_WRITE,
				ptr::null(),
				OPEN_EXISTING,
				0,
				ptr::null_mut(),
			))
		};
		OwnedHandle::try_from(handle).ok().map(Self)
	}

	/// Fills `output` with the device's answer to the control code, which takes no input; `None` when the device
	/// refuses, as when it went away or its answer does not fit.
	///
	/// # Safety
	/// Any bytes have to be a valid `T`.
	pub unsafe fn query<T>(&self, control_code: u32, output: &mut T) -> Option<()> {
		let mut returned = 0;
		// SAFETY: the output buffer is `output` with its size, and the caller vouches for any bytes written there.
		let succeeded = unsafe {
			DeviceIoControl(
				self.0.as_raw_handle(),
				control_code,
				ptr::null(),
				0,
				(&raw mut *output).cast(),
				size_of::<T>() as u32,
				&raw mut returned,
				ptr::null_mut(),
			)
		};
		win32::check(succeeded).ok()
	}
}
