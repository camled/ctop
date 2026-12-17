//! Types, status codes and buffers of the native API.

use std::ffi::c_void;
use std::io;
use std::slice;

use windows_sys::Wdk::System::SystemInformation::{
	NtQuerySystemInformation, SYSTEM_INFORMATION_CLASS,
};
use windows_sys::Win32::Foundation::{
	NTSTATUS, STATUS_BUFFER_OVERFLOW, STATUS_BUFFER_TOO_SMALL, STATUS_INFO_LENGTH_MISMATCH,
};

/// `UNICODE_STRING`: UTF-16 text the structure points to, not necessarily ending with a zero.
#[repr(C)]
pub struct UnicodeString {
	/// Length in bytes.
	length: u16,
	_maximum_length: u16,
	buffer: *const u16,
}

impl UnicodeString {
	/// The text's UTF-16 units.
	///
	/// # Safety
	/// The buffer must still hold the text the structure describes.
	pub unsafe fn units(&self) -> &[u16] {
		if self.buffer.is_null() {
			return &[];
		}
		// SAFETY: the caller guarantees the buffer holds `length` bytes of text.
		unsafe { slice::from_raw_parts(self.buffer, usize::from(self.length) / 2) }
	}
}

/// Runs a query that writes into the buffer, giving it the buffer's address and size in bytes and taking the size it
/// needs; while the query reports the buffer too small, grows it to that size, with `slack` bytes more for data that
/// can grow in between, and runs the query again. Gives the status of the last run.
pub fn query_into(
	buffer: &mut Vec<u64>,
	slack: usize,
	mut query: impl FnMut(*mut c_void, u32, &mut u32) -> NTSTATUS,
) -> NTSTATUS {
	loop {
		let mut needed = 0;
		let status = query(
			buffer.as_mut_ptr().cast(),
			size_of_val(buffer.as_slice()) as u32,
			&mut needed,
		);
		let words = (needed as usize + slack).div_ceil(size_of::<u64>());
		let too_small = matches!(
			status,
			STATUS_INFO_LENGTH_MISMATCH | STATUS_BUFFER_TOO_SMALL | STATUS_BUFFER_OVERFLOW
		);
		// A query that asks for no more than it had will not succeed with more either.
		if !too_small || words <= buffer.len() {
			return status;
		}
		buffer.resize(words, 0);
	}
}

/// Fills the buffer with system information of a size known only when read.
pub fn query_system_information(
	class: SYSTEM_INFORMATION_CLASS,
	query: &str,
	buffer: &mut Vec<u64>,
	slack: usize,
) -> io::Result<()> {
	let status = query_into(buffer, slack, |data, size, needed| {
		// SAFETY: the buffer's address and size go together, and the kernel writes no more than that.
		unsafe { NtQuerySystemInformation(class, data, size, needed) }
	});
	check(status, query)
}

/// The bytes of a buffer of words.
pub fn bytes(words: &[u64]) -> &[u8] {
	// SAFETY: the bytes of initialised words are initialised, and `u8` needs no alignment.
	unsafe { slice::from_raw_parts(words.as_ptr().cast(), size_of_val(words)) }
}

/// Fails with the status code and the name of the query when the status marks an error.
pub fn check(status: NTSTATUS, query: &str) -> io::Result<()> {
	if status < 0 {
		return Err(io::Error::other(format!(
			"{query}: NTSTATUS 0x{status:08X}"
		)));
	}
	Ok(())
}
