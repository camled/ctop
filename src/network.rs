//! Traffic of the network adapters, from the counters the network stack keeps for each interface.

use std::time::{Duration, Instant};
use std::{io, ptr, slice};

use windows_sys::Win32::NetworkManagement::IpHelper::{
	FreeMibTable, GetIfEntry2, GetIfTable2Ex, MIB_IF_ROW2, MibIfTableNormalWithoutStatistics,
};
use windows_sys::Win32::NetworkManagement::Ndis::NET_LUID_LH;

use crate::traffic::Traffic;
use crate::win32;

/// Bits of `InterfaceAndOperStatusFlags`.
const HARDWARE_INTERFACE: u8 = 1;
const FILTER_INTERFACE: u8 = 2;

/// How long the list of adapters is trusted before it is made again, so an adapter plugged in shows within that time.
/// Listing them is cheap, but reading the counters of all interfaces every sample costs several times more than
/// reading only the physical adapters'.
const LIST_LIFETIME: Duration = Duration::from_secs(30);

/// The physical network adapters. Virtual adapters and filters are left out, because what they carry passes through a
/// physical adapter too.
pub struct NetworkAdapters {
	interfaces: Vec<NET_LUID_LH>,
	listed: Instant,
}

impl NetworkAdapters {
	/// Lists the physical adapters there are now.
	pub fn list() -> io::Result<Self> {
		Ok(Self {
			interfaces: physical_interfaces()?,
			listed: Instant::now(),
		})
	}

	/// Lists the adapters again when the list is old enough that an adapter may have come or gone.
	pub fn follow_changes(&mut self) -> io::Result<()> {
		if self.listed.elapsed() >= LIST_LIFETIME {
			*self = Self::list()?;
		}
		Ok(())
	}

	/// Bytes received and sent by the adapters since the system started.
	pub fn traffic(&self) -> Traffic {
		self.interfaces
			.iter()
			.filter_map(|&interface| counters(interface))
			.fold(Traffic::default(), Traffic::add)
	}
}

fn physical_interfaces() -> io::Result<Vec<NET_LUID_LH>> {
	let mut table = ptr::null_mut();
	// SAFETY: the system allocates the table and puts its address in `table`.
	win32::check_error(unsafe {
		GetIfTable2Ex(MibIfTableNormalWithoutStatistics, &raw mut table)
	})?;
	// SAFETY: the table holds `NumEntries` rows, one after another, and stays until `FreeMibTable`.
	let rows: &[MIB_IF_ROW2] = unsafe {
		slice::from_raw_parts(
			(&raw const (*table).Table).cast(),
			(*table).NumEntries as usize,
		)
	};
	let interfaces = rows
		.iter()
		.filter(|row| is_physical(row))
		.map(|row| row.InterfaceLuid)
		.collect();
	// SAFETY: the table came from `GetIfTable2Ex` and nothing refers to it any more.
	unsafe { FreeMibTable(table.cast()) };
	Ok(interfaces)
}

fn is_physical(row: &MIB_IF_ROW2) -> bool {
	let flags = row.InterfaceAndOperStatusFlags._bitfield;
	flags & HARDWARE_INTERFACE != 0 && flags & FILTER_INTERFACE == 0
}

/// The interface's counts, or `None` when the adapter went away after it was listed; the next listing drops it.
fn counters(interface: NET_LUID_LH) -> Option<Traffic> {
	let mut row = MIB_IF_ROW2 {
		InterfaceLuid: interface,
		..Default::default()
	};
	// SAFETY: the row names the interface to read and is a valid structure for the function to fill.
	let error = unsafe { GetIfEntry2(&raw mut row) };
	win32::check_error(error).ok().map(|()| Traffic {
		incoming: row.InOctets,
		outgoing: row.OutOctets,
	})
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn listed_adapters_have_the_traffic_of_their_interfaces() {
		let adapters = NetworkAdapters::list().unwrap();

		let traffic = adapters.traffic();

		let interfaces = adapters.interfaces.len();
		assert!(
			interfaces == 0 || traffic.incoming > 0,
			"{interfaces} adapters, {traffic:?}"
		);
	}
}
