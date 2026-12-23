//! Drawing the readings into a frame laid out for the console.

mod bars;
mod graphs;
mod process_list;
mod style;
mod trend;
mod units;

use std::fmt::{self, Arguments, Display};
use std::time::Duration;

use crate::controls::{Controls, END_KEY, HIGHER_KEY, LOWER_KEY, Notice, YES_KEY};
use crate::filter::Filter;
use crate::free_space::DriveSpace;
use crate::layout::{Layout, Summary};
use crate::monitor::Monitor;
use crate::owners::Owner;
use crate::power::PowerMode;
use crate::screen::{Frame, Line, RESET};
use crate::settings::{FILTER_KEY, OWNER_KEY, QUIT_KEY, SORT_KEYS, Settings, TREE_KEY};
use crate::time_of_day::TimeOfDay;

use self::graphs::Blocks;
use self::style::{
	ACCENT, DIM, EFFICIENT_POWER_MODE, FIELD, FULL_SPEED_POWER_MODE, LOW_SPACE,
	PERFORMANCE_POWER_MODE, SAVING_POWER_MODE, SPECIAL_POWER_MODE, VERY_LOW_SPACE,
};
use self::trend::{Change, WHOLE};
use self::units::{byte_unit, gigabytes};

/// Cells between the entries of the key help and of the system line.
const GAP: usize = 2;
/// The time the graphs span shows in minutes from this many seconds on.
const HISTORY_MINUTES_FROM: f32 = 120.0;
/// The largest share of a drive that is little free space, and the largest that is very little.
const LOW_FREE_SHARE: f32 = 0.20;
const VERY_LOW_FREE_SHARE: f32 = 0.10;

/// Draws the readings with the characters the terminal can show.
pub struct View {
	blocks: Blocks,
}

impl View {
	/// A view for the terminal that draws the console.
	pub fn for_terminal() -> Self {
		Self {
			blocks: Blocks::for_terminal(),
		}
	}

	/// Draws the readings into an empty frame, following the layout.
	pub fn draw(&self, frame: &mut Frame, layout: &Layout, monitor: &Monitor, controls: &Controls) {
		let settings = &controls.settings;
		frame.clear();
		match layout.summary {
			Summary::Bars {
				space_before_cores,
				space_before_memory,
			} => {
				bars::cpu_total(line(frame, layout), monitor);
				if space_before_cores {
					frame.line(0);
				}
				core_grid(frame, layout, monitor);
				if space_before_memory {
					frame.line(0);
				}
				bars::memory(frame, layout, monitor);
			}
			Summary::History { grid, space_before } => {
				core_grid(frame, layout, monitor);
				if space_before {
					frame.line(0);
				}
				graphs::history(frame, layout, grid, monitor, self.blocks);
			}
		}
		if layout.spacing.before_system {
			frame.line(0);
		}
		let mut system_line = line(frame, layout);
		system(&mut system_line, monitor, settings.owner);
		history_span(&mut system_line, layout, settings);
		process_list::draw(frame, layout, monitor, controls);
		if layout.key_help {
			while frame.len() + 1 < layout.height {
				frame.line(0);
			}
			key_help(line(frame, layout), controls);
		}
	}
}

/// A new line of the frame, as wide as the layout.
fn line<'a>(frame: &'a mut Frame, layout: &Layout) -> Line<'a> {
	frame.line(layout.width)
}

/// The processor grid, when the layout has room for it.
fn core_grid(frame: &mut Frame, layout: &Layout, monitor: &Monitor) {
	if let Some(grid) = layout.core_grid {
		bars::core_grid(frame, layout, grid, monitor);
	}
}

/// The time of day, the uptime, the processes shown of all and their owner, the number of threads, the free space of
/// the fixed drives, the battery and the power mode.
fn system(line: &mut Line, monitor: &Monitor, owner: Option<Owner>) {
	time_of_day(line, monitor.time_of_day());
	line.repeat(' ', GAP);
	field(line, "Uptime", format_args!("{}", Uptime(monitor.uptime())));
	line.repeat(' ', GAP);
	process_count(line, monitor, owner);
	thread_count(line, monitor);
	free_space(line, monitor);
	battery(line, monitor);
	power_mode(line, monitor);
}

fn time_of_day(line: &mut Line, time: TimeOfDay) {
	line.style(RESET);
	line.print(format_args!("{:02}:{:02}", time.hour, time.minute));
}

/// The effective power mode in its colour, or a dash until the system reports it.
fn power_mode(line: &mut Line, monitor: &Monitor) {
	let mode = monitor.power_mode();
	line.repeat(' ', GAP);
	styled_field(
		line,
		"Power mode",
		mode.map_or(RESET, power_mode_style),
		format_args!("{}", mode.map_or("—", PowerMode::name)),
	);
}

/// The colour of a power mode: green for saving energy, plain for balanced, warm for performance, red for the plan
/// that never slows the processor, purple for the modes a game or a headset turns on.
fn power_mode_style(mode: PowerMode) -> &'static str {
	match mode {
		PowerMode::BatterySaver => SAVING_POWER_MODE,
		PowerMode::BestPowerEfficiency => EFFICIENT_POWER_MODE,
		PowerMode::Balanced => RESET,
		PowerMode::BestPerformance => PERFORMANCE_POWER_MODE,
		PowerMode::HighPerformance => FULL_SPEED_POWER_MODE,
		PowerMode::GameMode | PowerMode::MixedReality => SPECIAL_POWER_MODE,
	}
}

/// The processes of the owner, or all, with how many of them are shown when the filter leaves some out.
fn process_count(line: &mut Line, monitor: &Monitor, owner: Option<Owner>) {
	line.style(DIM);
	match owner {
		None => line.text("Processes"),
		Some(_) => line.print(format_args!("{} processes", owner_name(owner))),
	}
	line.style(RESET);
	let (shown, count) = (monitor.shown_count(), monitor.processes().count());
	if shown < count {
		line.print(format_args!(" {shown} /"));
	}
	line.style(counted(monitor.earlier().processes as f64, count as f64));
	line.print(format_args!(" {count}"));
}

/// The threads of all running processes.
fn thread_count(line: &mut Line, monitor: &Monitor) {
	let threads = monitor.processes().thread_count();
	line.repeat(' ', GAP);
	styled_field(
		line,
		"Threads",
		counted(monitor.earlier().threads.into(), threads.into()),
		format_args!("{threads}"),
	);
}

/// The battery's charge, on computers with a battery.
fn battery(line: &mut Line, monitor: &Monitor) {
	let Some(battery) = monitor.battery() else {
		return;
	};
	let percent = Change::since(
		monitor.earlier().battery.map(|earlier| earlier.percent),
		battery.percent,
	);
	let charging = if battery.charging { " charging" } else { "" };
	line.repeat(' ', GAP);
	styled_field(
		line,
		"Battery",
		percent.style(WHOLE, RESET),
		format_args!("{}%{charging}", battery.percent),
	);
}

/// The free space of each fixed drive, as `C: 412 GB`, after a label; in a warning colour, whether it changes or not,
/// while there is little of it.
fn free_space(line: &mut Line, monitor: &Monitor) {
	let earlier = &monitor.earlier().free_space;
	let mut drives = monitor.free_space().drives().peekable();
	if drives.peek().is_none() {
		return;
	}
	line.repeat(' ', GAP);
	line.style(DIM);
	line.text("Free");
	for (drive, space) in drives {
		let free = space.free as f64;
		let (divisor, unit) = byte_unit(free);
		let change = Change::since(earlier.of(drive).map(|before| before.free as f64), free);
		line.style(DIM);
		line.print(format_args!(" {drive}:"));
		line.style(low_space_style(space).unwrap_or_else(|| change.style(divisor, RESET)));
		line.print(format_args!(" {:.0} {unit}", free / divisor));
	}
}

/// The colour that warns of little free space on a drive; `None` when there is enough.
fn low_space_style(space: DriveSpace) -> Option<&'static str> {
	match space.free_share() {
		share if share <= VERY_LOW_FREE_SHARE => Some(VERY_LOW_SPACE),
		share if share <= LOW_FREE_SHARE => Some(LOW_SPACE),
		_ => None,
	}
}

/// What the key help and the system line call the processes of an owner, or all of them.
fn owner_name(owner: Option<Owner>) -> &'static str {
	match owner {
		None => "All",
		Some(Owner::User) => "User",
		Some(Owner::System) => "System",
	}
}

/// Time in its two largest units, as `2 d 5 h`, `3 h 41 min` or `12 min`.
struct Uptime(Duration);

impl Display for Uptime {
	fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
		let minutes = self.0.as_secs() / 60;
		let (hours, minutes) = (minutes / 60, minutes % 60);
		let (days, hours) = (hours / 24, hours % 24);
		match (days, hours) {
			(0, 0) => write!(formatter, "{minutes} min"),
			(0, _) => write!(formatter, "{hours} h {minutes} min"),
			_ => write!(formatter, "{days} d {hours} h"),
		}
	}
}

/// A dim label and its value, after a space.
fn field(line: &mut Line, label: &str, value: Arguments) {
	styled_field(line, label, RESET, value);
}

/// A dim label and its value after a space, in the given style.
fn styled_field(line: &mut Line, label: &str, style: &'static str, value: Arguments) {
	line.style(DIM);
	line.text(label);
	line.style(style);
	line.print(format_args!(" {value}"));
}

/// The style of a whole number by how it changed since the sample before.
fn counted(before: f64, now: f64) -> &'static str {
	Change::between(before, now).style(WHOLE, RESET)
}

/// Busy share of all processors.
fn cpu_busy(monitor: &Monitor) -> Change {
	Change::between(monitor.earlier().cpu, monitor.cpu().total().busy())
}

/// Share of physical memory in use.
fn memory_share(monitor: &Monitor) -> Change {
	Change::between(
		monitor.earlier().memory.used_share(),
		monitor.memory().used_share(),
	)
}

/// Physical memory in use, in gigabytes.
fn memory_used(monitor: &Monitor) -> Change {
	Change::between(
		gigabytes(monitor.earlier().memory.used),
		gigabytes(monitor.memory().used),
	)
}

/// The keys with what they do, the filter and the sampling interval, with the keys for the selected process when there
/// is one; only the filter and the keys that end its typing while it is typed; and a notice, when there is one, instead.
fn key_help(mut line: Line, controls: &Controls) {
	let settings = &controls.settings;
	match &controls.notice {
		None => {}
		Some(Notice::EndAsked { process, name }) => {
			line.print(format_args!("End {name} ({})?", process.id));
			next_key(&mut line, YES_KEY, "Yes");
			next_key(&mut line, "Any key", "No");
			return;
		}
		Some(Notice::Told(text)) => {
			line.text(text);
			return;
		}
	}
	if settings.filter.is_editing() {
		filter(&mut line, &settings.filter);
		next_key(&mut line, "Enter", "Keep");
		next_key(&mut line, "Esc", "Clear");
		return;
	}
	key(&mut line, QUIT_KEY, "Quit");
	for (sort_key, _, action) in SORT_KEYS {
		next_key(&mut line, sort_key, action);
	}
	next_key(&mut line, TREE_KEY, settings.arrangement.other().name());
	next_key(&mut line, OWNER_KEY, owner_name(settings.next_owner()));
	line.repeat(' ', GAP);
	filter(&mut line, &settings.filter);
	next_key(&mut line, "+/-", "Refresh");
	line.print(format_args!(" {:.1} s", settings.interval().as_secs_f32()));
	if controls.cursor.selected().is_some() {
		next_key(&mut line, END_KEY, "End");
		next_key(
			&mut line,
			format_args!("{LOWER_KEY}/{HIGHER_KEY}"),
			"Priority",
		);
	}
}

/// The time the graphs span, when they are shown.
fn history_span(line: &mut Line, layout: &Layout, settings: &Settings) {
	if let Summary::History { grid, .. } = layout.summary {
		let seconds = settings.interval().as_secs_f32() * grid.samples(layout.width) as f32;
		let (span, unit) = if seconds >= HISTORY_MINUTES_FROM {
			(seconds / 60.0, "min")
		} else {
			(seconds, "s")
		};
		line.repeat(' ', GAP);
		field(line, "History", format_args!("{span:.0} {unit}"));
	}
}

/// The filter key with the text, in a field when there is text or it is typed, with a cursor while it is typed.
fn filter(line: &mut Line, filter: &Filter) {
	key(line, FILTER_KEY, "Filter");
	if filter.is_clear() {
		return;
	}
	line.text(" ");
	line.style(FIELD);
	line.text(filter.text());
	if filter.is_editing() {
		line.text("▏");
	}
	line.style(RESET);
}

/// A key and what it does, after the gap from the entry before.
fn next_key(line: &mut Line, name: impl Display, action: &str) {
	line.repeat(' ', GAP);
	key(line, name, action);
}

fn key(line: &mut Line, name: impl Display, action: &str) {
	line.style(ACCENT);
	line.print(format_args!("{name}"));
	line.style(RESET);
	line.print(format_args!(" {action}"));
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn free_space_warns_from_a_fifth_and_alarms_from_a_tenth() {
		let style = |free| low_space_style(DriveSpace { free, size: 1000 });

		assert_eq!(style(201), None);
		assert_eq!(style(200), Some(LOW_SPACE));
		assert_eq!(style(101), Some(LOW_SPACE));
		assert_eq!(style(100), Some(VERY_LOW_SPACE));
		assert_eq!(style(0), Some(VERY_LOW_SPACE));
	}

	#[test]
	fn uptime_shows_its_two_largest_units() {
		let minutes = |minutes: u64| Uptime(Duration::from_secs(minutes * 60)).to_string();

		assert_eq!(minutes(12), "12 min");
		assert_eq!(minutes(3 * 60 + 41), "3 h 41 min");
		assert_eq!(minutes((2 * 24 + 5) * 60 + 59), "2 d 5 h");
	}
}
