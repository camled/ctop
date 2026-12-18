//! All readings of the system, sampled together, with their history.

use std::io;
use std::thread;
use std::time::Duration;

use windows_sys::Win32::System::SystemInformation::GetTickCount64;

use crate::battery::Battery;
use crate::clock::ClockMonitor;
use crate::command_lines::CommandLines;
use crate::core_kinds::CoreKinds;
use crate::cpu::{CpuMonitor, MAX_PROCESSORS};
use crate::disks::Disks;
use crate::history::{History, Stack};
use crate::memory::Memory;
use crate::network::NetworkAdapters;
use crate::owners::Owners;
use crate::power::PowerWatch;
use crate::processes::{Process, ProcessTable};
use crate::shown::{Branch, Selection, ShownProcesses};
use crate::traffic::{Throughput, ThroughputMeter};

/// Time between the baseline sample and the first one shown, so the first frame already has the load of processes.
const WARM_UP: Duration = Duration::from_millis(250);

/// The recent samples of the loads and the traffic: CPU kernel time under the whole busy time, memory in use as one
/// part, and the bytes per second coming in under all bytes per second.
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
	pub memory: Memory,
	pub disk: Throughput,
	pub network: Throughput,
	pub processes: usize,
	pub threads: u32,
	pub battery: Option<Battery>,
}

impl Default for Readings {
	fn default() -> Self {
		Self {
			cores: [0.0; MAX_PROCESSORS],
			cpu: 0.0,
			megahertz: None,
			memory: Memory::default(),
			disk: Throughput::default(),
			network: Throughput::default(),
			processes: 0,
			threads: 0,
			battery: None,
		}
	}
}

/// All readings of the system.
pub struct Monitor {
	cpu: CpuMonitor,
	core_kinds: CoreKinds,
	clock: ClockMonitor,
	processes: ProcessTable,
	shown: ShownProcesses,
	owners: Owners,
	command_lines: CommandLines,
	memory: Memory,
	disks: Disks,
	disk: ThroughputMeter,
	network_adapters: NetworkAdapters,
	network: ThroughputMeter,
	power: PowerWatch,
	battery: Option<Battery>,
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
			processes: ProcessTable::default(),
			shown: ShownProcesses::default(),
			owners: Owners::new()?,
			command_lines: CommandLines::new(),
			memory: Memory::default(),
			disks: Disks::open(),
			disk: ThroughputMeter::default(),
			network_adapters: NetworkAdapters::list()?,
			network: ThroughputMeter::default(),
			power: PowerWatch::start()?,
			battery: None,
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
		let memory = self.memory.used_share();
		self.histories.cpu.push(Stack {
			lower: cpu.kernel,
			whole: cpu.busy(),
		});
		self.histories.memory.push(Stack {
			lower: memory,
			whole: memory,
		});
		self.histories
			.disk
			.push(traffic_sample(self.disk.throughput()));
		self.histories
			.network
			.push(traffic_sample(self.network.throughput()));
		Ok(())
	}

	/// Shows the selected processes in order, the busiest first.
	pub fn rank_processes(&mut self, selection: Selection) {
		self.shown.rank(&self.processes, &self.owners, selection);
	}

	/// Shows the processes as a tree, children in order: the selected processes and their ancestors.
	pub fn arrange_process_tree(&mut self, selection: Selection) {
		self.shown
			.arrange_tree(&self.processes, &self.owners, selection);
	}

	/// Keeps the owners of all processes known, which choosing processes by owner needs.
	pub fn follow_owners(&mut self) {
		let all = self.processes.all().iter().map(|process| process.key);
		self.owners.follow(&self.processes, all);
	}

	/// Keeps the owners of the first `count` processes shown known.
	pub fn follow_shown_owners(&mut self, count: usize) {
		let shown = self.shown.first(&self.processes, count);
		self.owners
			.follow(&self.processes, shown.map(|(process, _)| process.key));
	}

	/// Keeps the command lines of the first `count` processes shown known.
	pub fn follow_command_lines(&mut self, count: usize) {
		let shown = self.shown.first(&self.processes, count);
		self.command_lines
			.follow(&self.processes, shown.map(|(process, _)| process.key));
	}

	/// The first `count` processes shown, or all when there are fewer, with their places in the tree.
	pub fn shown_processes(&self, count: usize) -> impl Iterator<Item = (&Process, Branch)> {
		self.shown.first(&self.processes, count)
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

	/// Bytes received and sent per second by the network adapters.
	pub fn network(&self) -> Throughput {
		self.network.throughput()
	}

	/// The effective power mode, as Windows settings name it, once the system has reported it.
	pub fn power_mode(&self) -> Option<&'static str> {
		self.power.mode_name()
	}

	/// The battery's charge; `None` without a battery.
	pub fn battery(&self) -> Option<Battery> {
		self.battery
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
		let seconds = self.cpu.seconds();
		self.processes.sample(seconds)?;
		self.memory = Memory::read()?;
		self.disks.follow_changes();
		self.disk.count(self.disks.traffic(), seconds);
		self.network_adapters.follow_changes()?;
		self.network.count(self.network_adapters.traffic(), seconds);
		self.battery = Battery::read();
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
			memory: self.memory,
			disk: self.disk.throughput(),
			network: self.network.throughput(),
			processes: self.processes.count(),
			threads: self.processes.thread_count(),
			battery: self.battery,
		}
	}
}

fn traffic_sample(throughput: Throughput) -> Stack {
	Stack {
		lower: throughput.incoming,
		whole: throughput.total(),
	}
}
