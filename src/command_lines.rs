//! Command lines of processes, read once in each process's life and only for the processes shown.

use std::os::windows::io::AsRawHandle;

use windows_sys::Wdk::System::Threading::{
	NtQueryInformationProcess, ProcessCommandLineInformation,
};

use crate::nt::{self, UnicodeString};
use crate::per_process::PerProcess;
use crate::processes::{ProcessKey, ProcessTable};
use crate::win32;

/// Room for a typical command line, so most are read with one call.
const INITIAL_BUFFER_WORDS: usize = 512;

/// Command lines of the processes shown so far that are still running.
pub struct CommandLines {
	known: PerProcess<Box<str>>,
	/// Words, not bytes, because the structure the kernel writes at its start needs 8-byte alignment.
	buffer: Vec<u64>,
}

impl CommandLines {
	/// No command lines yet.
	pub fn new() -> Self {
		Self {
			known: PerProcess::default(),
			buffer: vec![0; INITIAL_BUFFER_WORDS],
		}
	}

	/// Forgets the command lines of the processes the table no longer lists.
	pub fn forget_unlisted(&mut self, table: &ProcessTable) {
		self.known.forget_unlisted(table);
	}

	/// Reads the command lines of shown processes seen for the first time.
	pub fn learn(&mut self, shown: impl Iterator<Item = ProcessKey>) {
		let buffer = &mut self.buffer;
		self.known.learn(shown, |key| {
			read_command_line(key.id, buffer)
				.unwrap_or_default()
				.into_boxed_str()
		});
	}

	/// The command line of a shown process; empty when the system does not give it, as for protected processes.
	pub fn of(&self, key: ProcessKey) -> &str {
		self.known.get(key).map_or("", |command_line| command_line)
	}
}

/// The process's command line, or `None` when the process cannot be opened or queried, which is expected for
/// protected and system processes and shows as an empty column, as in Task Manager.
fn read_command_line(id: u32, buffer: &mut Vec<u64>) -> Option<String> {
	let process = win32::open_process(id)?;
	let status = nt::query_into(buffer, 0, |data, size, needed| {
		// SAFETY: the buffer's address and size go together, and the kernel writes no more than that.
		unsafe {
			NtQueryInformationProcess(
				process.as_raw_handle(),
				ProcessCommandLineInformation,
				data,
				size,
				needed,
			)
		}
	});
	if status < 0 {
		return None;
	}
	// SAFETY: on success the buffer starts with a string structure pointing to text later in the same buffer.
	let units = unsafe { (*buffer.as_ptr().cast::<UnicodeString>()).units() };
	Some(String::from_utf16_lossy(units))
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn own_command_line_names_the_program() {
		let mut buffer = vec![0; 1];
		let command_line = read_command_line(std::process::id(), &mut buffer).unwrap();

		assert!(command_line.contains("ctop"), "{command_line}");
	}
}
