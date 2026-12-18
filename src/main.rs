//! ctop: a console monitor of processors, memory, disks, the network, the power mode and processes for Windows, made
//! to cost the system as little as possible.

mod battery;
mod clock;
mod command_lines;
mod console;
mod core_kinds;
mod cpu;
mod disks;
mod filter;
mod history;
mod layout;
mod memory;
mod monitor;
mod network;
mod nt;
mod owners;
mod per_process;
mod power;
mod processes;
mod screen;
mod settings;
mod shown;
mod traffic;
mod view;
mod win32;

use std::io;
use std::process::ExitCode;
use std::time::Instant;

use windows_sys::Win32::System::Threading::{
	BELOW_NORMAL_PRIORITY_CLASS, GetCurrentProcess, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
	PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
	ProcessPowerThrottling, SetPriorityClass, SetProcessInformation,
};

use crate::console::{Console, Input};
use crate::layout::Layout;
use crate::monitor::Monitor;
use crate::screen::{Frame, Screen};
use crate::settings::Settings;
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
	let mut display = Display::for_console(&console);
	let mut settings = Settings::default();
	let mut next_sample = Instant::now();
	loop {
		let now = Instant::now();
		if now >= next_sample {
			monitor.sample()?;
			next_sample = now + settings.interval();
			display.show(&mut console, &mut monitor, &settings)?;
			continue;
		}
		match console.wait_for_input(next_sample - now)? {
			Some(Input::Character(key)) => {
				let Some(changed) = settings.after_key(key) else {
					return Ok(());
				};
				settings = changed;
				display.show(&mut console, &mut monitor, &settings)?;
			}
			Some(Input::Resized) => display.show(&mut console, &mut monitor, &settings)?,
			Some(Input::Ignored) | None => {}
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
	fn for_console(console: &Console) -> Self {
		Self {
			frame: Frame::default(),
			screen: Screen::default(),
			view: View::for_console(console),
		}
	}

	/// Lays out a frame for the console's size, puts the processes it shows in order and shows the frame.
	fn show(
		&mut self,
		console: &mut Console,
		monitor: &mut Monitor,
		settings: &Settings,
	) -> io::Result<()> {
		let size = console.size()?;
		let layout = Layout::new(size, monitor.cpu().cores().len());
		if settings.owner.is_some() {
			monitor.follow_owners();
		}
		if settings.tree {
			monitor.arrange_process_tree(settings.selection());
		} else {
			monitor.rank_processes(settings.selection());
		}
		let (rows, columns) = (layout.process_rows, layout.process_columns);
		if columns.user {
			monitor.follow_shown_owners(rows);
		}
		if columns.command_line_width > 0 {
			monitor.follow_command_lines(rows);
		}
		self.view.draw(&mut self.frame, &layout, monitor, settings);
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
