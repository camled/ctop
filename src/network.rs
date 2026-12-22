//! Traffic of the network adapters, from the counters the network stack keeps for each interface.

use std::time::{Duration, Instant};
use std::{io, ptr, slice};

use windows_sys::Win32::NetworkManagement::IpHelper::{
	FreeMibTable, GetIfEntry2, GetIfTable2Ex, MIB_IF_ROW2, MibIfTableNormalWithoutStatistics,
};
use windows_sys::Win32::NetworkManagement::Ndis::NET_LUID_LH;

use crate::traffic::{Throughput, ThroughputMeter, Traffic};
use crate::win32;

/// Bits of `InterfaceAndOperStatusFlags`.
const HARDWARE_INTERFACE: u8 = 1;
const FILTER_INTERFACE: u8 = 2;

/// How long the list of adapters is trusted before it is made again, so an adapter plugged in or used for the first
/// time shows within that time. Listing them is cheap, but reading the counters of all interfaces every sample costs
/// several times more than reading only the physical adapters'.
const LIST_LIFETIME: Duration = Duration::from_secs(30);

/// The physical network adapters. Virtual adapters and filters are left out, because what they carry passes through a
/// physical adapter too, and so are adapters that have carried nothing since the system started, as the several that
/// Windows makes for a Wi-Fi card, because reading each costs as much as reading the one in use.
pub struct NetworkAdapters {
	/// The `NET_LUID` values of the adapters.
	interfaces: Vec<u64>,
	listed: Instant,
	meter: ThroughputMeter,
}

impl NetworkAdapters {
	/// Lists the physical adapters there are now.
	pub fn list() -> io::Result<Self> {
		Ok(Self {
			interfaces: used_interfaces()?,
			listed: Instant::now(),
			meter: ThroughputMeter::default(),
		})
	}

	/// Measures the throughput over the `seconds` since the previous sample.
	pub fn sample(&mut self, seconds: f32) -> io::Result<()> {
		if self.listed.elapsed() >= LIST_LIFETIME {
			self.list_again()?;
		}
		self.meter.count(self.traffic(), seconds);
		Ok(())
	}

	/// Bytes received and sent per second between the last two samples.
	pub fn throughput(&self) -> Throughput {
		self.meter.throughput()
	}

	/// Lists the adapters that there are now. What a new one carried before it was listed must not count as carried
	/// since the last sample, so a changed list starts the counts over.
	fn list_again(&mut self) -> io::Result<()> {
		let interfaces = used_interfaces()?;
		if interfaces != self.interfaces {
			self.interfaces = interfaces;
			self.meter.restart();
		}
		self.listed = Instant::now();
		Ok(())
	}

	/// Bytes received and sent by the adapters since the system started.
	fn traffic(&self) -> Traffic {
		self.interfaces
			.iter()
			.filter_map(|&interface| counters(interface))
			.fold(Traffic::default(), Traffic::add)
	}
}

/// The physical adapters that have carried anything since the system started.
fn used_interfaces() -> io::Result<Vec<u64>> {
	let mut interfaces = physical_interfaces()?;
	interfaces.retain(|&interface| {
		counters(interface).is_some_and(|traffic| traffic != Traffic::default())
	});
	Ok(interfaces)
}

fn physical_interfaces() -> io::Result<Vec<u64>> {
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
		// SAFETY: every member of the union covers the same 64 bits, as this one gives them whole.
		.map(|row| unsafe { row.InterfaceLuid.Value })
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
fn counters(interface: u64) -> Option<Traffic> {
	let mut row = MIB_IF_ROW2 {
		InterfaceLuid: NET_LUID_LH { Value: interface },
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
	fn listed_adapters_have_carried_traffic() {
		let adapters = NetworkAdapters::list().unwrap();

		assert!(
			adapters
				.interfaces
				.iter()
				.all(|&interface| counters(interface) != Some(Traffic::default()))
		);
	}
}
