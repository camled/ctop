//! All readings of the system, sampled together, with their history.

use std::io;
use std::ops::Range;
use std::thread;
use std::time::Duration;

use windows_sys::Win32::System::SystemInformation::GetTickCount64;

use crate::battery::Battery;
use crate::clock::ClockMonitor;
use crate::command_lines::CommandLines;
use crate::core_kinds::CoreKinds;
use crate::cpu::{CpuMonitor, MAX_PROCESSORS};
use crate::disks::Disks;
use crate::energy::PowerMeter;
use crate::free_space::{FixedDrives, FreeSpace};
use crate::history::{History, Stack};
use crate::memory::Memory;
use crate::network::NetworkAdapters;
use crate::owners::Owners;
use crate::power::{PowerMode, PowerWatch};
use crate::processes::{Process, ProcessKey, ProcessTable};
use crate::shown::{Branch, Selection, ShownProcesses};
use crate::time_of_day::TimeOfDay;
use crate::traffic::{Throughput, ThroughputMeter};
use crate::win32;

/// Time between the baseline sample and the first one shown, so the first frame already has the load of processes.
const WARM_UP: Duration = Duration::from_millis(250);

/// The recent samples of the loads and the traffic: CPU kernel time under the whole busy time, memory in use
/// under all that holds anything, and the bytes per second coming in under all bytes per second.
pub struct Histories {
	pub cpu: History,
	pub memory: History,
	pub disk: History,
	pub network: History,
}

/// The values shown of a sample, kept to tell which way each went by the next one.
#[derive(Clone, Copy)]
pub struct Readings {
	/// Busy share of each processor.
	pub cores: [f32; MAX_PROCESSORS],
	/// Busy share of all processors together.
	pub cpu: f32,
	pub megahertz: Option<f32>,
	pub watts: Option<f32>,
	pub memory: Memory,
	pub disk: Throughput,
	pub network: Throughput,
	pub processes: usize,
	pub threads: u32,
	pub battery: Option<Battery>,
	pub free_space: FreeSpace,
}

impl Default for Readings {
	fn default() -> Self {
		Self {
			cores: [0.0; MAX_PROCESSORS],
			cpu: 0.0,
			megahertz: None,
			watts: None,
			memory: Memory::default(),
			disk: Throughput::default(),
			network: Throughput::default(),
			processes: 0,
			threads: 0,
			battery: None,
			free_space: FreeSpace::default(),
		}
	}
}

/// All readings of the system.
pub struct Monitor {
	cpu: CpuMonitor,
	core_kinds: CoreKinds,
	clock: ClockMonitor,
	power_meter: PowerMeter,
	processes: ProcessTable,
	shown: ShownProcesses,
	owners: Owners,
	command_lines: CommandLines,
	memory: Memory,
	disks: Disks,
	disk: ThroughputMeter,
	fixed_drives: FixedDrives,
	network: NetworkAdapters,
	power: PowerWatch,
	battery: Option<Battery>,
	time_of_day: TimeOfDay,
	uptime: Duration,
	histories: Histories,
	earlier: Readings,
}

impl Monitor {
	/// Takes a baseline sample, so the next one measures load over a short time instead of since the system started.
	pub fn start() -> io::Result<Self> {
		let mut monitor = Self {
			cpu: CpuMonitor::new(),
			core_kinds: CoreKinds::read(),
			clock: ClockMonitor::new()?,
			power_meter: PowerMeter::find(),
			processes: ProcessTable::default(),
			shown: ShownProcesses::default(),
			owners: Owners::new()?,
			command_lines: CommandLines::new(),
			memory: Memory::default(),
			disks: Disks::open(),
			disk: ThroughputMeter::default(),
			fixed_drives: FixedDrives::default(),
			network: NetworkAdapters::list()?,
			power: PowerWatch::start()?,
			battery: None,
			time_of_day: TimeOfDay::default(),
			uptime: Duration::ZERO,
			histories: Histories {
				cpu: History::new(),
				memory: History::new(),
				disk: History::new(),
				network: History::new(),
			},
			earlier: Readings::default(),
		};
		monitor.measure()?;
		thread::sleep(WARM_UP);
		Ok(monitor)
	}

	/// Measures everything and adds the loads and the traffic to their history.
	pub fn sample(&mut self) -> io::Result<()> {
		self.measure()?;
		let cpu = self.cpu.total();
		self.histories.cpu.push(Stack {
			lower: cpu.kernel,
			whole: cpu.busy(),
		});
		self.histories.memory.push(Stack {
			lower: self.memory.used_share(),
			whole: self.memory.filled_share(),
		});
		self.histories
			.disk
			.push(traffic_sample(self.disk.throughput()));
		self.histories
			.network
			.push(traffic_sample(self.network.throughput()));
		Ok(())
	}

	/// Shows the selected processes in order, as a list or a tree; learns the owners of all processes first when the
	/// selection goes by owner.
	pub fn arrange_processes(&mut self, selection: Selection) {
		if selection.owner.is_some() {
			self.owners
				.learn(self.processes.all().iter().map(|process| process.key));
		}
		self.shown.arrange(&self.processes, &self.owners, selection);
	}

	/// Learns the owners of the processes shown in the range of rows.
	pub fn learn_shown_owners(&mut self, rows: Range<usize>) {
		self.owners.learn(self.shown.keys(&self.processes, rows));
	}

	/// Learns the command lines of the processes shown in the range of rows.
	pub fn learn_command_lines(&mut self, rows: Range<usize>) {
		self.command_lines
			.learn(self.shown.keys(&self.processes, rows));
	}

	/// The processes shown in the range of rows, as far as there are any, with their places in the tree.
	pub fn shown_processes(&self, rows: Range<usize>) -> impl Iterator<Item = (&Process, Branch)> {
		self.shown.window(&self.processes, rows)
	}

	/// The process shown in the row; `None` past the last.
	pub fn shown_key(&self, position: usize) -> Option<ProcessKey> {
		self.shown.key_at(&self.processes, position)
	}

	/// The row the process is shown in; `None` when it is not shown.
	pub fn shown_position(&self, key: ProcessKey) -> Option<usize> {
		self.shown.position_of(&self.processes, key)
	}

	/// Number of processes shown, of all in the list or the tree, not only of those that fit.
	pub fn shown_count(&self) -> usize {
		self.shown.count()
	}

	/// Load of the processors.
	pub fn cpu(&self) -> &CpuMonitor {
		&self.cpu
	}

	/// Which processors are performance cores and which efficiency cores.
	pub fn core_kinds(&self) -> CoreKinds {
		self.core_kinds
	}

	/// Average clock speed of the processors, in megahertz; `None` when the system does not count it.
	pub fn megahertz(&self) -> Option<f32> {
		self.clock.megahertz()
	}

	/// Power the processors draw, in watts; `None` when the system does not measure it.
	pub fn watts(&self) -> Option<f32> {
		self.power_meter.watts()
	}

	/// All processes of the last sample.
	pub fn processes(&self) -> &ProcessTable {
		&self.processes
	}

	/// Who runs the processes.
	pub fn owners(&self) -> &Owners {
		&self.owners
	}

	/// Command lines of the processes shown.
	pub fn command_lines(&self) -> &CommandLines {
		&self.command_lines
	}

	/// Use of physical memory.
	pub fn memory(&self) -> Memory {
		self.memory
	}

	/// Bytes read and written per second by the disks.
	pub fn disk(&self) -> Throughput {
		self.disk.throughput()
	}

	/// Free space of the fixed drives.
	pub fn free_space(&self) -> &FreeSpace {
		self.fixed_drives.free_space()
	}

	/// Bytes received and sent per second by the network adapters.
	pub fn network(&self) -> Throughput {
		self.network.throughput()
	}

	/// The effective power mode, once the system has reported it.
	pub fn power_mode(&self) -> Option<PowerMode> {
		self.power.mode()
	}

	/// The battery's charge; `None` without a battery.
	pub fn battery(&self) -> Option<Battery> {
		self.battery
	}

	/// The local time of day of the last sample.
	pub fn time_of_day(&self) -> TimeOfDay {
		self.time_of_day
	}

	/// Time since the system started.
	pub fn uptime(&self) -> Duration {
		self.uptime
	}

	/// The values shown of the sample before the last.
	pub fn earlier(&self) -> &Readings {
		&self.earlier
	}

	/// Recent samples of the loads and the traffic.
	pub fn histories(&self) -> &Histories {
		&self.histories
	}

	fn measure(&mut self) -> io::Result<()> {
		self.earlier = self.readings();
		self.cpu.sample()?;
		self.clock.sample()?;
		self.power_meter.sample();
		let seconds = self.cpu.seconds();
		self.processes.sample(seconds)?;
		self.owners.forget_unlisted(&self.processes);
		self.command_lines.forget_unlisted(&self.processes);
		self.memory = Memory::read()?;
		let drive_letters = win32::drive_letters();
		self.disks.follow_changes(drive_letters);
		self.disk.count(self.disks.traffic(), seconds);
		self.fixed_drives.sample(drive_letters);
		self.network.sample(seconds)?;
		self.battery = Battery::read();
		self.time_of_day = TimeOfDay::read();
		// SAFETY: plain query of the time since the system started.
		self.uptime = Duration::from_millis(unsafe { GetTickCount64() });
		Ok(())
	}

	fn readings(&self) -> Readings {
		let mut cores = [0.0; MAX_PROCESSORS];
		for (core, load) in cores.iter_mut().zip(self.cpu.cores()) {
			*core = load.busy();
		}
		Readings {
			cores,
			cpu: self.cpu.total().busy(),
			megahertz: self.clock.megahertz(),
			watts: self.power_meter.watts(),
			memory: self.memory,
			disk: self.disk.throughput(),
			network: self.network.throughput(),
			processes: self.processes.count(),
			threads: self.processes.thread_count(),
			battery: self.battery,
			free_space: *self.fixed_drives.free_space(),
		}
	}
}

fn traffic_sample(throughput: Throughput) -> Stack {
	Stack {
		lower: throughput.incoming,
		whole: throughput.total(),
	}
}
