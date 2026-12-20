//! What the user can do to a process: end it or change its priority.

use std::io;
use std::os::windows::io::{AsRawHandle, OwnedHandle};

use windows_sys::Win32::Foundation::FILETIME;
use windows_sys::Win32::System::Threading::{
	ABOVE_NORMAL_PRIORITY_CLASS, BELOW_NORMAL_PRIORITY_CLASS, GetPriorityClass, GetProcessTimes,
	HIGH_PRIORITY_CLASS, IDLE_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, PROCESS_ACCESS_RIGHTS,
	PROCESS_CREATION_FLAGS, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_INFORMATION,
	PROCESS_TERMINATE, REALTIME_PRIORITY_CLASS, SetPriorityClass, TerminateProcess,
};

use crate::processes::ProcessKey;
use crate::win32;

/// The exit code of a process ended by the user, as Task Manager gives it.
const ENDED_EXIT_CODE: u32 = 1;

/// The priority classes from the lowest, with their names in Task Manager. Real time comes last and is never set: it
/// can starve the system, input included.
const PRIORITY_CLASSES: [(PROCESS_CREATION_FLAGS, &str); 6] = [
	(IDLE_PRIORITY_CLASS, "Low"),
	(BELOW_NORMAL_PRIORITY_CLASS, "Below normal"),
	(NORMAL_PRIORITY_CLASS, "Normal"),
	(ABOVE_NORMAL_PRIORITY_CLASS, "Above normal"),
	(HIGH_PRIORITY_CLASS, "High"),
	(REALTIME_PRIORITY_CLASS, "Realtime"),
];
/// Index of the highest class the user can step to: the one below real time.
const HIGHEST_SET: usize = PRIORITY_CLASSES.len() - 2;

/// Which way to change a priority.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
	Lower,
	Higher,
}

/// Ends the process.
pub fn end(process: ProcessKey) -> io::Result<()> {
	let handle = open(process, PROCESS_TERMINATE)?;
	// SAFETY: the handle has the right to end the process.
	win32::check(unsafe { TerminateProcess(handle.as_raw_handle(), ENDED_EXIT_CODE) })
}

/// Moves the process's priority one class the given way, no higher than high, and returns the name of the class it
/// has after.
pub fn change_priority(process: ProcessKey, step: Step) -> io::Result<&'static str> {
	let handle = open(process, PROCESS_SET_INFORMATION)?;
	// SAFETY: the handle has the right to query the process.
	let class = unsafe { GetPriorityClass(handle.as_raw_handle()) };
	let current = PRIORITY_CLASSES
		.iter()
		.position(|&(known, _)| known == class)
		.ok_or_else(io::Error::last_os_error)?;
	let next = match step {
		Step::Lower => current.saturating_sub(1),
		// Real time, set by another program, stays: stepping up from it would lower the priority.
		Step::Higher if current >= HIGHEST_SET => current,
		Step::Higher => current + 1,
	};
	let (class, name) = PRIORITY_CLASSES[next];
	// SAFETY: the handle has the right to set the process's information.
	win32::check(unsafe { SetPriorityClass(handle.as_raw_handle(), class) })?;
	Ok(name)
}

/// Opens the process with the access, and with the right to read its creation time, which tells it from a process
/// that took its id after it ended.
fn open(process: ProcessKey, access: PROCESS_ACCESS_RIGHTS) -> io::Result<OwnedHandle> {
	let handle = win32::open_process_for(process.id, access | PROCESS_QUERY_LIMITED_INFORMATION)?;
	if created(&handle)? != process.created {
		return Err(io::Error::from(io::ErrorKind::NotFound));
	}
	Ok(handle)
}

fn created(process: &OwnedHandle) -> io::Result<i64> {
	let mut times = [FILETIME::default(); 4];
	let [creation, exit, kernel, user] = &mut times;
	// SAFETY: the handle has the right to query the process, and each pointer is a structure for the function to fill.
	win32::check(unsafe {
		GetProcessTimes(process.as_raw_handle(), creation, exit, kernel, user)
	})?;
	Ok(
		(u64::from(creation.dwHighDateTime) << 32 | u64::from(creation.dwLowDateTime))
			.cast_signed(),
	)
}

#[cfg(test)]
mod tests {
	use std::os::windows::process::CommandExt;
	use std::process::{Child, Command, Stdio};

	use super::*;
	use crate::processes::ProcessTable;

	/// A command prompt of normal priority that waits for input that never comes, with its key. The priority is set
	/// because a process started from a below-normal one, as on GitHub's runners, inherits its class.
	fn waiting_process() -> (Child, ProcessKey) {
		let child = Command::new("cmd.exe")
			.stdin(Stdio::piped())
			.stdout(Stdio::null())
			.creation_flags(NORMAL_PRIORITY_CLASS)
			.spawn()
			.unwrap();
		let mut table = ProcessTable::default();
		table.sample(0.0).unwrap();
		let key = table
			.all()
			.iter()
			.find(|process| process.key.id == child.id())
			.unwrap()
			.key;
		(child, key)
	}

	#[test]
	fn ended_process_exits_with_the_code_of_ended_processes() {
		let (mut child, key) = waiting_process();

		end(key).unwrap();

		assert_eq!(child.wait().unwrap().code(), Some(ENDED_EXIT_CODE as i32));
	}

	#[test]
	fn process_that_took_over_the_id_is_left_alone() {
		let (mut child, key) = waiting_process();
		let earlier = ProcessKey {
			created: key.created - 1,
			..key
		};

		let error = end(earlier).unwrap_err();

		assert_eq!(error.kind(), io::ErrorKind::NotFound);
		assert!(child.try_wait().unwrap().is_none());
		child.kill().unwrap();
	}

	#[test]
	fn priority_steps_one_class_and_never_to_realtime() {
		let (mut child, key) = waiting_process();

		assert_eq!(change_priority(key, Step::Lower).unwrap(), "Below normal");
		for _ in 0..PRIORITY_CLASSES.len() {
			change_priority(key, Step::Higher).unwrap();
		}
		assert_eq!(change_priority(key, Step::Higher).unwrap(), "High");

		child.kill().unwrap();
	}
}
