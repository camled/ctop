//! Power the processors draw, from the energy meters built into them, which Windows reads for every user.

use std::mem::offset_of;
use std::ptr;

use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
	CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW,
	CM_Get_Device_Interface_ListW, CR_SUCCESS,
};
use windows_sys::Win32::Foundation::GENERIC_READ;
use windows_sys::Win32::System::Power::{
	EMI_CHANNEL_MEASUREMENT_DATA, EMI_CHANNEL_V2, EMI_METADATA_V2, GUID_DEVICE_ENERGY_METER,
	IOCTL_EMI_GET_MEASUREMENT, IOCTL_EMI_GET_METADATA,
};

use crate::device::Device;

/// The end of the name of the channel that measures a whole processor package, as `RAPL_Package0_PKG`; the others
/// measure its parts or the memory.
const PACKAGE_CHANNEL: &str = "_PKG";
/// Room for the measurements of a meter; processors have up to four channels.
const MAX_CHANNELS: usize = 16;
/// Size of a UTF-16 unit. A meter's description is read as such units, because its channels lie one right after another,
/// each as long as its name, not aligned as the structures are; the offsets below count in them too.
const UNIT: usize = size_of::<u16>();
/// Room for a meter's description.
const DESCRIPTION_LENGTH: usize = 1024;
const CHANNEL_COUNT: usize = offset_of!(EMI_METADATA_V2, ChannelCount) / UNIT;
const CHANNELS: usize = offset_of!(EMI_METADATA_V2, Channels) / UNIT;
/// Offset in a channel of the size of its name in bytes.
const NAME_SIZE: usize = offset_of!(EMI_CHANNEL_V2, ChannelNameSize) / UNIT;
/// Offset in a channel of its name; the next channel follows the name.
const NAME: usize = offset_of!(EMI_CHANNEL_V2, ChannelName) / UNIT;
/// Watts in a picowatt-hour per 100 ns, the units the meters count energy and time in.
const WATTS_PER_COUNT: f64 = 3600.0 * 1e-12 / 100e-9;

/// The meter of a processor package.
struct Package {
	meter: Device,
	/// The place of the package's channel in the measurements.
	channel: usize,
	counted: EMI_CHANNEL_MEASUREMENT_DATA,
}

impl Package {
	/// The meter of the path, or `None` when it measures something else than a processor package.
	fn open(path: &[u16]) -> Option<Self> {
		let meter = Device::open(path, GENERIC_READ)?;
		let mut description = [0u16; DESCRIPTION_LENGTH];
		// SAFETY: any bytes are valid integers.
		unsafe { meter.query(IOCTL_EMI_GET_METADATA, &mut description) }?;
		Some(Self {
			channel: package_channel(&description)?,
			meter,
			counted: EMI_CHANNEL_MEASUREMENT_DATA::default(),
		})
	}

	/// Power drawn since the previous sample, in watts.
	fn sample(&mut self) -> Option<f32> {
		let mut channels = [EMI_CHANNEL_MEASUREMENT_DATA::default(); MAX_CHANNELS];
		// SAFETY: the measurements are made of integers, valid with any bytes.
		unsafe { self.meter.query(IOCTL_EMI_GET_MEASUREMENT, &mut channels) }?;
		let before = self.counted;
		self.counted = channels[self.channel];
		power(before, self.counted)
	}
}

/// The power the processors draw together over the last sampling period.
pub struct PowerMeter {
	packages: Vec<Package>,
	watts: Option<f32>,
}

impl PowerMeter {
	/// Finds the meters of the processors; the first `sample` measures the power since they started counting.
	pub fn find() -> Self {
		let paths = energy_meters();
		Self {
			packages: paths
				.split_inclusive(|&unit| unit == 0)
				.filter_map(Package::open)
				.collect(),
			watts: None,
		}
	}

	/// Measures the power since the previous sample.
	pub fn sample(&mut self) {
		self.watts = self
			.packages
			.iter_mut()
			.filter_map(Package::sample)
			.reduce(|sum, watts| sum + watts);
	}

	/// Power drawn over the last sampling period, in watts; `None` when the system does not measure it.
	pub fn watts(&self) -> Option<f32> {
		self.watts
	}
}

/// The paths of all energy meters, each ended by a zero, with one more zero after the last; empty when there are none.
fn energy_meters() -> Vec<u16> {
	let mut length = 0;
	// SAFETY: the length is written to `length`; no device is named, so the meters of all devices count.
	let result = unsafe {
		CM_Get_Device_Interface_List_SizeW(
			&raw mut length,
			&GUID_DEVICE_ENERGY_METER,
			ptr::null(),
			CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
		)
	};
	if result != CR_SUCCESS {
		return Vec::new();
	}
	let mut paths = vec![0; length as usize];
	// SAFETY: the buffer is `paths` with its length.
	let result = unsafe {
		CM_Get_Device_Interface_ListW(
			&GUID_DEVICE_ENERGY_METER,
			ptr::null(),
			paths.as_mut_ptr(),
			length,
			CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
		)
	};
	if result == CR_SUCCESS {
		paths
	} else {
		Vec::new()
	}
}

/// The place of the channel that measures a whole package among those in an `EMI_METADATA_V2`; `None` when the meter
/// has none.
fn package_channel(description: &[u16]) -> Option<usize> {
	let count = usize::from(*description.get(CHANNEL_COUNT)?);
	let mut channels = description.get(CHANNELS..)?;
	for index in 0..count.min(MAX_CHANNELS) {
		let name_end = NAME + usize::from(*channels.get(NAME_SIZE)?) / UNIT;
		let name = String::from_utf16_lossy(channels.get(NAME..name_end)?);
		if name.trim_end_matches('\0').ends_with(PACKAGE_CHANNEL) {
			return Some(index);
		}
		channels = &channels[name_end..];
	}
	None
}

/// Average power between two measurements, in watts; `None` when no time passed or the meter started anew.
fn power(before: EMI_CHANNEL_MEASUREMENT_DATA, after: EMI_CHANNEL_MEASUREMENT_DATA) -> Option<f32> {
	let energy = after.AbsoluteEnergy.checked_sub(before.AbsoluteEnergy)?;
	let time = after.AbsoluteTime.checked_sub(before.AbsoluteTime)?;
	(time > 0).then(|| (energy as f64 / time as f64 * WATTS_PER_COUNT) as f32)
}

#[cfg(test)]
mod tests {
	use super::*;

	fn description(channel_names: &[&str]) -> Vec<u16> {
		let mut description = vec![0; CHANNELS];
		description[CHANNEL_COUNT] = channel_names.len() as u16;
		for name in channel_names {
			let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
			description.extend([0, 0, size_of_val(name.as_slice()) as u16]);
			description.extend(name);
		}
		description
	}

	fn measurement(energy: u64, time: u64) -> EMI_CHANNEL_MEASUREMENT_DATA {
		EMI_CHANNEL_MEASUREMENT_DATA {
			AbsoluteEnergy: energy,
			AbsoluteTime: time,
		}
	}

	#[test]
	fn package_channel_is_found_among_the_parts_of_the_package() {
		let description = description(&["RAPL_Package0_DRAM", "RAPL_Package0_PKG"]);

		assert_eq!(package_channel(&description), Some(1));
	}

	#[test]
	fn meter_of_a_single_core_has_no_package_channel() {
		assert_eq!(
			package_channel(&description(&["RAPL_Package0_Core2_CORE"])),
			None
		);
	}

	#[test]
	fn watt_hour_in_an_hour_is_a_watt() {
		let (watt_hour, hour) = (1_000_000_000_000, 36_000_000_000);

		let watts = power(measurement(5, 7), measurement(5 + watt_hour, 7 + hour)).unwrap();

		assert!((watts - 1.0).abs() < 0.001, "{watts} W");
	}

	#[test]
	fn power_is_unknown_when_no_time_passed_or_the_meter_started_anew() {
		assert_eq!(power(measurement(1, 5), measurement(1, 5)), None);
		assert_eq!(power(measurement(9, 5), measurement(1, 6)), None);
	}

	#[test]
	fn measured_power_is_one_a_processor_can_draw() {
		let mut meter = PowerMeter::find();
		meter.sample();
		std::thread::sleep(std::time::Duration::from_millis(200));

		meter.sample();

		// A virtual machine, as a CI runner can be, has no meter.
		if let Some(watts) = meter.watts() {
			assert!((0.0..2000.0).contains(&watts), "{watts} W");
		}
	}
}
