//! The process list: a header and a row for each process shown, with as many columns as the width allows.

use std::fmt::Arguments;

use crate::layout::{
	COMMAND_LINE_GAP, CPU_WIDTH, DISK_WIDTH, Layout, MEMORY_WIDTH, NAME_GAP, PID_WIDTH,
	ProcessColumns, THREADS_WIDTH, USER_GAP, USER_NAME_WIDTH,
};
use crate::monitor::Monitor;
use crate::processes::{Process, SortKey};
use crate::screen::{Frame, Line, RESET};
use crate::shown::Branch;

use super::line;
use super::style::{DIM, HEADER, SORTED_HEADER};
use super::units::{GIGABYTE, MEGABYTE, byte_unit};

/// A process's CPU share below this shows as 0.0, so it is dimmed like nothing.
const VISIBLE_CPU_SHARE: f32 = 0.0005;
/// A process's disk rate below this, in bytes per second, shows as 0.0 MB/s, so it is dimmed like nothing.
const VISIBLE_DISK_RATE: f32 = 0.05 * MEGABYTE as f32;
/// Width of the unit after the memory amount, as ` GB`.
const MEMORY_UNIT_WIDTH: usize = 3;
/// Width of the unit after the disk rate, as ` MB/s`.
const DISK_UNIT_WIDTH: usize = 5;

/// The header and the rows the layout has room for, under an empty line when there is room for it too.
pub(super) fn draw(frame: &mut Frame, layout: &Layout, monitor: &Monitor, sort: SortKey) {
	if layout.process_rows == 0 {
		return;
	}
	if layout.spacing.before_processes {
		frame.line(0);
	}
	header(line(frame, layout), layout.process_columns, sort);
	for (process, branch) in monitor.shown_processes(layout.process_rows) {
		row(
			line(frame, layout),
			layout.process_columns,
			monitor,
			(process, branch),
		);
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
	mut line: Line,
	columns: ProcessColumns,
	monitor: &Monitor,
	(process, branch): (&Process, Branch),
) {
	if columns.pid {
		line.style(DIM);
		line.print(format_args!("{:>PID_WIDTH$}", process.key.id));
		line.repeat(' ', NAME_GAP);
	}
	name(
		&mut line,
		columns.name_width,
		branch,
		monitor.processes().name(process),
	);
	dim_below(&mut line, process.cpu, VISIBLE_CPU_SHARE);
	line.print(format_args!(
		" {:>width$.1}",
		process.cpu * 100.0,
		width = CPU_WIDTH - 1
	));
	if columns.memory {
		line.style(RESET);
		memory_size(&mut line, process.memory);
	}
	if columns.disk {
		dim_below(&mut line, process.disk, VISIBLE_DISK_RATE);
		line.print(format_args!(
			" {:>width$.1} MB/s",
			f64::from(process.disk) / MEGABYTE,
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

/// Dims a reading too small to show as more than nothing.
fn dim_below(line: &mut Line, reading: f32, visible: f32) {
	line.style(if reading < visible { DIM } else { RESET });
}

/// The name after the dim lines of its branch, which take no more than half the column.
fn name(line: &mut Line, width: usize, branch: Branch, name: impl Iterator<Item = char> + Clone) {
	let guides = guides(branch).flat_map(str::chars).take(width / 2);
	let indent = guides.clone().count();
	line.style(DIM);
	line.fit(guides, indent);
	line.style(RESET);
	line.fit(name, width - indent);
}

/// What goes before the name of a process in the tree, three cells for each level below the roots: lines that run on
/// past the ancestors with siblings below, and the branch to the process.
fn guides(branch: Branch) -> impl Iterator<Item = &'static str> + Clone {
	let ancestors = (1..branch.depth).map(move |depth| {
		if branch.continuing.checked_shr(depth).unwrap_or(0) & 1 == 1 {
			"│  "
		} else {
			"   "
		}
	});
	let own = (branch.depth > 0).then_some(if branch.last { "└─ " } else { "├─ " });
	ancestors.chain(own)
}

/// The memory column: gigabytes with a decimal, smaller amounts whole.
fn memory_size(line: &mut Line, bytes: u64) {
	let bytes = bytes as f64;
	let (divisor, unit) = byte_unit(bytes);
	let decimals = usize::from(bytes >= GIGABYTE);
	line.print(format_args!(
		" {:>width$.decimals$} {unit}",
		bytes / divisor,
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
