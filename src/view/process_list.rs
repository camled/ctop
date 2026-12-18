//! The process list: a header and a row for each process shown, with as many columns as the width allows.

use std::fmt::Arguments;

use crate::controls::Controls;
use crate::layout::{
	COMMAND_LINE_GAP, CPU_WIDTH, DISK_WIDTH, Layout, MEMORY_WIDTH, NAME_GAP, PID_WIDTH,
	ProcessColumns, THREADS_WIDTH, USER_GAP, USER_NAME_WIDTH,
};
use crate::monitor::Monitor;
use crate::processes::{Process, SortKey};
use crate::screen::{Frame, Line, RESET};
use crate::shown::Branch;

use super::line;
use super::style::{DIM, ENDED, HEADER, SELECTED, SORTED_HEADER, STARTED};
use super::trend::{Change, ONE_DECIMAL, decimal_step};
use super::units::{GIGABYTE, MEGABYTE, byte_unit};

/// A process's CPU share below this shows as 0.0, so it is dimmed like nothing.
const VISIBLE_CPU_SHARE: f32 = 0.0005;
/// A process's disk rate below this, in bytes per second, shows as 0.0 MB/s, so it is dimmed like nothing.
const VISIBLE_DISK_RATE: f32 = 0.05 * MEGABYTE as f32;
/// The step of the CPU share, shown in percent with one decimal.
const CPU_STEP: f64 = 0.001;
/// Width of the unit after the memory amount, as ` GB`.
const MEMORY_UNIT_WIDTH: usize = 3;
/// Width of the unit after the disk rate, as ` MB/s`.
const DISK_UNIT_WIDTH: usize = 5;

/// The header and the rows in view, as many as the layout has room for, the selected one on its own background, under
/// an empty line when there is room for it too.
pub(super) fn draw(frame: &mut Frame, layout: &Layout, monitor: &Monitor, controls: &Controls) {
	if layout.process_rows == 0 {
		return;
	}
	if layout.spacing.before_processes {
		frame.line(0);
	}
	header(
		line(frame, layout),
		layout.process_columns,
		controls.settings.sort,
	);
	let top = controls.cursor.top();
	let selected_row = controls.cursor.selected_row();
	let shown = monitor.shown_processes(top..top + layout.process_rows);
	for (index, shown) in shown.enumerate() {
		let mut line = line(frame, layout);
		let selected = selected_row == Some(index);
		if selected {
			line.underlay(SELECTED);
		}
		row(&mut line, layout.process_columns, monitor, shown);
		if selected {
			// The background runs on to the end of the line, past the columns.
			line.repeat(' ', line.room());
		}
	}
}

// Every column after the name starts with a space, which its width includes.

fn header(mut line: Line, columns: ProcessColumns, sort: SortKey) {
	line.style(HEADER);
	if columns.pid {
		line.print(format_args!("{:>PID_WIDTH$}", "PID"));
		line.repeat(' ', NAME_GAP);
	}
	line.fit("Name".chars(), columns.name_width);
	header_cell(
		&mut line,
		sort == SortKey::Cpu,
		format_args!(" {:>width$}", "CPU%", width = CPU_WIDTH - 1),
	);
	if columns.memory {
		header_cell(
			&mut line,
			sort == SortKey::Memory,
			format_args!(" {:>width$}", "Memory", width = MEMORY_WIDTH - 1),
		);
	}
	if columns.disk {
		header_cell(
			&mut line,
			sort == SortKey::Disk,
			format_args!(" {:>width$}", "Disk", width = DISK_WIDTH - 1),
		);
	}
	if columns.threads {
		line.print(format_args!(
			" {:>width$}",
			"Thrds",
			width = THREADS_WIDTH - 1
		));
	}
	if columns.user {
		line.repeat(' ', USER_GAP);
		line.fit("User".chars(), USER_NAME_WIDTH);
	}
	if columns.command_line_width > 0 {
		line.repeat(' ', COMMAND_LINE_GAP);
		line.fit("Command line".chars(), columns.command_line_width);
	}
}

fn header_cell(line: &mut Line, sorted: bool, text: Arguments) {
	if sorted {
		line.style(SORTED_HEADER);
	}
	line.print(text);
	line.style(HEADER);
}

fn row(
	line: &mut Line,
	columns: ProcessColumns,
	monitor: &Monitor,
	(process, branch): (&Process, Branch),
) {
	if columns.pid {
		line.style(DIM);
		line.print(format_args!("{:>PID_WIDTH$}", process.key.id));
		line.repeat(' ', NAME_GAP);
	}
	let indent = branch_guides(line, columns.name_width, branch);
	line.style(name_style(process));
	line.fit(
		monitor.processes().name(process),
		columns.name_width - indent,
	);
	let (used, earlier) = (process.used, process.earlier.unwrap_or(process.used));
	let cpu = Change::between(earlier.cpu, used.cpu);
	line.style(cpu.style(CPU_STEP, dim_below(used.cpu, VISIBLE_CPU_SHARE)));
	line.print(format_args!(
		" {:>width$.1}",
		cpu.now * 100.0,
		width = CPU_WIDTH - 1
	));
	if columns.memory {
		memory_size(
			line,
			Change::between(earlier.memory as f64, used.memory as f64),
		);
	}
	if columns.disk {
		let in_megabytes = |rate: f32| f64::from(rate) / MEGABYTE;
		let disk = Change::between(in_megabytes(earlier.disk), in_megabytes(used.disk));
		line.style(disk.style(ONE_DECIMAL, dim_below(used.disk, VISIBLE_DISK_RATE)));
		line.print(format_args!(
			" {:>width$.1} MB/s",
			disk.now,
			width = DISK_WIDTH - 1 - DISK_UNIT_WIDTH
		));
	}
	if columns.threads {
		line.style(DIM);
		line.print(format_args!(
			" {:>width$}",
			process.threads,
			width = THREADS_WIDTH - 1
		));
	}
	if columns.user {
		line.style(DIM);
		line.repeat(' ', USER_GAP);
		line.fit(monitor.owners().name(process.key).chars(), USER_NAME_WIDTH);
	}
	if columns.command_line_width > 0 {
		line.style(DIM);
		line.repeat(' ', COMMAND_LINE_GAP);
		line.fit(
			monitor.command_lines().of(process.key).chars(),
			columns.command_line_width,
		);
	}
}

/// The style of a reading: dim when too small to show as more than nothing.
fn dim_below(reading: f32, visible: f32) -> &'static str {
	if reading < visible { DIM } else { RESET }
}

/// The dim lines of the branch before the name, which take no more than half the name column; returns their width.
fn branch_guides(line: &mut Line, width: usize, branch: Branch) -> usize {
	let guides = guides(branch).flat_map(str::chars).take(width / 2);
	let indent = guides.clone().count();
	line.style(DIM);
	line.fit(guides, indent);
	indent
}

/// The style of a process's name, marked in the sample it started or ended in.
fn name_style(process: &Process) -> &'static str {
	if process.ended {
		ENDED
	} else if process.earlier.is_none() {
		STARTED
	} else {
		RESET
	}
}

/// What goes before the name of a process in the tree, three cells for each level below the roots: lines that run on
/// past the ancestors with siblings below, and the branch to the process.
fn guides(branch: Branch) -> impl Iterator<Item = &'static str> + Clone {
	let ancestors = (1..branch.depth).map(move |depth| {
		if branch.continues_at(depth) {
			"│  "
		} else {
			"   "
		}
	});
	let own = (branch.depth > 0).then_some(if branch.last { "└─ " } else { "├─ " });
	ancestors.chain(own)
}

/// The memory column: gigabytes with a decimal, smaller amounts whole, in the colour of its change.
fn memory_size(line: &mut Line, bytes: Change) {
	let (divisor, unit) = byte_unit(bytes.now);
	let decimals = usize::from(bytes.now >= GIGABYTE);
	line.style(bytes.style(divisor * decimal_step(decimals), RESET));
	line.print(format_args!(
		" {:>width$.decimals$} {unit}",
		bytes.now / divisor,
		width = MEMORY_WIDTH - 1 - MEMORY_UNIT_WIDTH
	));
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn guides_continue_the_lines_of_ancestors_with_siblings_below() {
		let branch = Branch {
			depth: 3,
			continuing: 0b010,
			last: true,
		};

		assert_eq!(guides(branch).collect::<String>(), "│     └─ ");
	}
}
