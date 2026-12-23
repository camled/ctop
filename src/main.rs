//! ctop: a console monitor of processors, memory, disks, the network, the power mode and processes for Windows, made
//! to cost the system as little as possible.

mod battery;
mod clock;
mod command_lines;
mod console;
mod controls;
mod core_kinds;
mod cpu;
mod cursor;
mod device;
mod disks;
mod energy;
mod filter;
mod free_space;
mod history;
mod layout;
mod memory;
mod monitor;
mod network;
mod nt;
mod owners;
mod per_process;
mod power;
mod process_control;
mod processes;
mod screen;
mod settings;
mod shown;
mod time_of_day;
mod traffic;
mod view;
mod win32;

use std::io;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Threading::{
	BELOW_NORMAL_PRIORITY_CLASS, GetCurrentProcess, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
	PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
	ProcessPowerThrottling, SetPriorityClass, SetProcessInformation,
};

use crate::console::{Console, Input};
use crate::controls::Controls;
use crate::layout::Layout;
use crate::monitor::Monitor;
use crate::screen::{Frame, Screen};
use crate::view::View;

fn main() -> ExitCode {
	match run() {
		Ok(()) => ExitCode::SUCCESS,
		Err(error) => {
			eprintln!("ctop: {error}");
			ExitCode::FAILURE
		}
	}
}

fn run() -> io::Result<()> {
	yield_to_other_programs()?;
	let mut console = Console::open()?;
	let mut monitor = Monitor::start()?;
	let mut display = Display::for_terminal();
	let mut controls = Controls::default();
	let mut next_sample = Instant::now();
	loop {
		let now = Instant::now();
		if now >= next_sample {
			monitor.sample()?;
			next_sample = now + controls.settings.interval();
			display.show(&mut console, &mut monitor, &mut controls)?;
			continue;
		}
		// Everything the user did since is taken before the next frame, so a held or pasted key costs one frame, not one
		// for each character.
		let mut input = console.wait_for_input(next_sample - now)?;
		let mut changed = false;
		while let Some(event) = input {
			changed |= !matches!(event, Input::Ignored);
			controls.act_on(event, &monitor);
			if controls.quits() {
				return Ok(());
			}
			input = console.wait_for_input(Duration::ZERO)?;
		}
		if changed {
			display.show(&mut console, &mut monitor, &mut controls)?;
		}
	}
}

/// What turns readings into what the console shows.
struct Display {
	frame: Frame,
	screen: Screen,
	view: View,
}

impl Display {
	fn for_terminal() -> Self {
		Self {
			frame: Frame::default(),
			screen: Screen::default(),
			view: View::for_terminal(),
		}
	}

	/// Lays out a frame for the console's size, puts the processes it shows in order, keeps the cursor on the selected
	/// one and shows the frame.
	fn show(
		&mut self,
		console: &mut Console,
		monitor: &mut Monitor,
		controls: &mut Controls,
	) -> io::Result<()> {
		let size = console.size()?;
		let layout = Layout::new(size, monitor.cpu().cores().len());
		monitor.arrange_processes(controls.settings.selection());
		controls.cursor.follow(monitor, layout.process_rows);
		let top = controls.cursor.top();
		let rows = top..top + layout.process_rows;
		let columns = layout.process_columns;
		if columns.user {
			monitor.learn_shown_owners(rows.clone());
		}
		if columns.command_line_width > 0 {
			monitor.learn_command_lines(rows);
		}
		self.view.draw(&mut self.frame, &layout, monitor, controls);
		self.screen.show(&mut self.frame, size, console)
	}
}

/// Runs the program below normal priority and, on hybrid processors, on the efficient cores, so it never takes time
/// from what it watches.
fn yield_to_other_programs() -> io::Result<()> {
	// SAFETY: the pseudo-handle of the own process needs no closing.
	let process = unsafe { GetCurrentProcess() };
	// SAFETY: plain change of the own process's priority.
	win32::check(unsafe { SetPriorityClass(process, BELOW_NORMAL_PRIORITY_CLASS) })?;
	let throttling = PROCESS_POWER_THROTTLING_STATE {
		Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
		ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
		StateMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
	};
	// SAFETY: the structure matches the information class and its size is passed with it.
	win32::check(unsafe {
		SetProcessInformation(
			process,
			ProcessPowerThrottling,
			(&raw const throttling).cast(),
			size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
		)
	})
}
