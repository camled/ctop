//! Who runs each process: the user running ctop, or the system and other accounts. Each process is asked once in its
//! life, and each account's name is looked up once.

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use windows_sys::Wdk::Storage::FileSystem::{
	NtOpenProcessToken, NtQueryInformationToken, RtlLengthSid,
};
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Security::{
	LookupAccountSidW, SID_NAME_USE, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use crate::per_process::PerProcess;
use crate::processes::{ProcessKey, ProcessTable};
use crate::win32;

/// Room for `TOKEN_USER` and the longest SID, in 8-byte words, because the structure starts with a pointer.
const TOKEN_USER_WORDS: usize = 16;
/// Room for an account or domain name, in UTF-16 units; longer names are not looked up.
const NAME_UNITS: usize = 256;

/// Who runs a process.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Owner {
	/// The user running ctop, elevated or not.
	User,
	/// The system, services and other users, and processes that do not let themselves be asked.
	System,
}

/// Owners of the running processes asked so far.
pub struct Owners {
	accounts: Accounts,
	/// Index of each asked process's account; `None` when the process cannot be asked.
	known: PerProcess<Option<usize>>,
}

impl Owners {
	/// No processes asked yet, and the user running ctop.
	pub fn new() -> io::Result<Self> {
		// SAFETY: the pseudo-handle of the own process needs no closing.
		let user = sid_of_process(unsafe { GetCurrentProcess() })
			.ok_or_else(|| io::Error::other("cannot read the user running ctop"))?;
		Ok(Self {
			accounts: Accounts {
				user,
				seen: Vec::new(),
			},
			known: PerProcess::default(),
		})
	}

	/// Forgets the owners of the processes the table no longer lists.
	pub fn forget_unlisted(&mut self, table: &ProcessTable) {
		self.known.forget_unlisted(table);
	}

	/// Asks the owners of the given processes that are new.
	pub fn learn(&mut self, processes: impl Iterator<Item = ProcessKey>) {
		let accounts = &mut self.accounts;
		self.known
			.learn(processes, |key| accounts.of_process(key.id));
	}

	/// Who runs the process; the system for processes not asked or that cannot be asked.
	pub fn of(&self, key: ProcessKey) -> Owner {
		self.account(key)
			.map_or(Owner::System, |account| account.owner)
	}

	/// Name of the account that runs the process; empty when the process cannot be asked, as for protected ones.
	pub fn name(&self, key: ProcessKey) -> &str {
		self.account(key).map_or("", |account| &account.name)
	}

	fn account(&self, key: ProcessKey) -> Option<&Account> {
		let index = (*self.known.get(key)?)?;
		Some(&self.accounts.seen[index])
	}
}

/// An account that runs processes.
struct Account {
	sid: Box<[u8]>,
	name: Box<str>,
	owner: Owner,
}

/// The accounts that run processes.
struct Accounts {
	/// SID of the user running ctop.
	user: Box<[u8]>,
	seen: Vec<Account>,
}

impl Accounts {
	/// Index of the account that runs the process, which is added when new; `None` when the process cannot be asked.
	fn of_process(&mut self, id: u32) -> Option<usize> {
		let process = win32::open_process(id)?;
		let sid = sid_of_process(process.as_raw_handle())?;
		if let Some(index) = self.seen.iter().position(|account| account.sid == sid) {
			return Some(index);
		}
		let (owner, name) = if sid == self.user {
			(Owner::User, user_name(&sid))
		} else {
			(Owner::System, account_name(&sid))
		};
		self.seen.push(Account {
			sid,
			name: name.into_boxed_str(),
			owner,
		});
		Some(self.seen.len() - 1)
	}
}

/// The SID of the account the process runs as; `None` when the system does not tell, as for processes of other
/// accounts to a user without administrator rights. Asked through ntdll, which every process has loaded, not advapi32,
/// which would add to the memory of ctop.
fn sid_of_process(process: HANDLE) -> Option<Box<[u8]>> {
	let mut token = std::ptr::null_mut();
	// SAFETY: plain open of the process's token for queries.
	if unsafe { NtOpenProcessToken(process, TOKEN_QUERY, &raw mut token) } < 0 {
		return None;
	}
	// SAFETY: the token was just opened and is owned here alone.
	let token = unsafe { OwnedHandle::from_raw_handle(token) };
	let mut buffer = [0u64; TOKEN_USER_WORDS];
	let mut needed = 0;
	// SAFETY: the buffer's address and size go together, and the system writes no more than that.
	let status = unsafe {
		NtQueryInformationToken(
			token.as_raw_handle(),
			TokenUser,
			buffer.as_mut_ptr().cast(),
			size_of_val(&buffer) as u32,
			&raw mut needed,
		)
	};
	if status < 0 {
		return None;
	}
	// SAFETY: the buffer holds a `TOKEN_USER` and is aligned for it; its SID points into the buffer, and
	// `RtlLengthSid` gives the SID's length.
	Some(unsafe {
		let sid = (*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid;
		std::slice::from_raw_parts(sid.cast::<u8>(), RtlLengthSid(sid) as usize).into()
	})
}

/// The name of the user running ctop, which Windows keeps in the environment, so advapi32 is loaded only for the
/// accounts of other processes, which a user without administrator rights does not see.
fn user_name(sid: &[u8]) -> String {
	std::env::var("USERNAME").unwrap_or_else(|_| account_name(sid))
}

/// The account's name without its domain; empty when the system cannot name it.
fn account_name(sid: &[u8]) -> String {
	let mut name = [0u16; NAME_UNITS];
	let mut domain = [0u16; NAME_UNITS];
	let (mut name_length, mut domain_length) = (NAME_UNITS as u32, NAME_UNITS as u32);
	let mut kind: SID_NAME_USE = 0;
	// SAFETY: the SID is a whole SID, the buffers go with their lengths, and the system writes no more than that.
	let found = unsafe {
		LookupAccountSidW(
			std::ptr::null(),
			sid.as_ptr().cast_mut().cast(),
			name.as_mut_ptr(),
			&raw mut name_length,
			domain.as_mut_ptr(),
			&raw mut domain_length,
			&raw mut kind,
		)
	};
	if found == 0 {
		return String::new();
	}
	String::from_utf16_lossy(&name[..name_length as usize])
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn own_process_belongs_to_the_user_and_the_system_process_to_the_system() {
		let mut owners = Owners::new().unwrap();
		let accounts = &mut owners.accounts;

		let own = accounts.of_process(std::process::id()).unwrap();
		let system = accounts.of_process(4);

		assert_eq!(accounts.seen[own].owner, Owner::User);
		assert!(!accounts.seen[own].name.is_empty());
		assert!(system.is_none_or(|index| accounts.seen[index].owner == Owner::System));
	}
}
