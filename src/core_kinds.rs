//! Which processors are performance cores and which efficiency cores, on processors that have both.

use std::{iter, ptr};

use windows_sys::Win32::System::SystemInformation::{
	CpuSetInformation, GetSystemCpuSetInformation, SYSTEM_CPU_SET_INFORMATION,
};

use crate::{nt, win32};

/// Room for the CPU sets of a full processor group, 64 bytes each, twice the present size, in 8-byte words for the
/// alignment of the entries. Machines with more processors are servers, whose cores are all of one kind.
const BUFFER_WORDS: usize = 64 * 64 / 8;

/// Kind of a processor core.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CoreKind {
	Performance,
	Efficiency,
}

/// The kinds of the processors of the first group.
#[derive(Clone, Copy, Default)]
pub struct CoreKinds {
	/// A bit for each efficiency core; none when all cores are alike.
	efficiency: u64,
}

impl CoreKinds {
	/// Reads the kinds, which do not change while the system runs; all cores count as alike when the system does not
	/// tell.
	pub fn read() -> Self {
		let mut buffer = [0u64; BUFFER_WORDS];
		let mut length = 0;
		// SAFETY: the buffer's address and size go together, and the system writes no more than that.
		let read = win32::check(unsafe {
			GetSystemCpuSetInformation(
				buffer.as_mut_ptr().cast(),
				size_of_val(&buffer) as u32,
				&raw mut length,
				ptr::null_mut(),
				0,
			)
		});
		match read {
			Ok(()) => Self::of_cpu_sets(&nt::bytes(&buffer)[..length as usize]),
			Err(_) => Self::default(),
		}
	}

	/// The kind of the processor; `None` when all cores are alike.
	pub fn of(self, processor: usize) -> Option<CoreKind> {
		if self.efficiency == 0 {
			return None;
		}
		Some(if self.efficiency >> processor & 1 == 1 {
			CoreKind::Efficiency
		} else {
			CoreKind::Performance
		})
	}

	/// Performance cores are those of the highest efficiency class, which counts up from the most efficient.
	fn of_cpu_sets(sets: &[u8]) -> Self {
		let classes = classes(sets);
		let Some(performance) = classes.clone().map(|(_, class)| class).max() else {
			return Self::default();
		};
		let efficiency = classes
			.filter(|&(_, class)| class < performance)
			.fold(0, |bits, (processor, _)| {
				bits | 1u64.checked_shl(processor.into()).unwrap_or(0)
			});
		Self { efficiency }
	}
}

/// Index and efficiency class of each processor of the first group, from the CPU sets the system wrote.
fn classes(sets: &[u8]) -> impl Iterator<Item = (u8, u8)> + Clone {
	let mut offset = 0;
	iter::from_fn(move || {
		let rest = sets.get(offset..)?;
		if rest.len() < size_of::<SYSTEM_CPU_SET_INFORMATION>() {
			return None;
		}
		// SAFETY: the bytes hold a whole entry; it is read unaligned, as each entry says its own size.
		let set =
			unsafe { ptr::read_unaligned(rest.as_ptr().cast::<SYSTEM_CPU_SET_INFORMATION>()) };
		if set.Size == 0 {
			return None;
		}
		offset += set.Size as usize;
		Some(set)
	})
	.filter(|set| set.Type == CpuSetInformation)
	// SAFETY: entries of this type hold a CPU set.
	.map(|set| unsafe { set.Anonymous.CpuSet })
	.filter(|cpu_set| cpu_set.Group == 0)
	.map(|cpu_set| (cpu_set.LogicalProcessorIndex, cpu_set.EfficiencyClass))
}

#[cfg(test)]
mod tests {
	use windows_sys::Win32::System::SystemInformation::{
		SYSTEM_CPU_SET_INFORMATION_0, SYSTEM_CPU_SET_INFORMATION_0_0,
	};

	use super::*;

	fn kinds_of(classes: &[u8]) -> CoreKinds {
		let sets: Vec<SYSTEM_CPU_SET_INFORMATION> = (0..)
			.zip(classes)
			.map(|(processor, &class)| SYSTEM_CPU_SET_INFORMATION {
				Size: size_of::<SYSTEM_CPU_SET_INFORMATION>() as u32,
				Type: CpuSetInformation,
				Anonymous: SYSTEM_CPU_SET_INFORMATION_0 {
					CpuSet: SYSTEM_CPU_SET_INFORMATION_0_0 {
						LogicalProcessorIndex: processor,
						EfficiencyClass: class,
						..Default::default()
					},
				},
			})
			.collect();
		// SAFETY: the bytes of the initialised entries.
		let bytes = unsafe {
			std::slice::from_raw_parts(sets.as_ptr().cast(), size_of_val(sets.as_slice()))
		};
		CoreKinds::of_cpu_sets(bytes)
	}

	#[test]
	fn cores_below_the_highest_efficiency_class_are_efficiency_cores() {
		let kinds = kinds_of(&[1, 1, 0, 0]);

		assert_eq!(kinds.of(1), Some(CoreKind::Performance));
		assert_eq!(kinds.of(2), Some(CoreKind::Efficiency));
	}

	#[test]
	fn cores_of_one_class_have_no_kind() {
		assert_eq!(kinds_of(&[0, 0]).of(0), None);
	}
}
