//! Bars of load: of each processor, and of the CPU and memory when there is no room for their history.

use crate::core_kinds::CoreKind;
use crate::cpu::Load;
use crate::layout::{CoreGrid, LABEL_WIDTH, Layout, PERCENT_WIDTH};
use crate::monitor::Monitor;
use crate::screen::{Frame, Line, RESET};

use super::style::{
	ACCENT, DIM, EFFICIENCY_CORE, EFFICIENCY_KERNEL_TIME, EFFICIENCY_USER_TIME, KERNEL_TIME,
	MEMORY_USED, PERFORMANCE_CORE, TRACK, USER_TIME,
};
use super::trend::{Change, ONE_DECIMAL, WHOLE_PERCENT};
use super::units::gigabytes;
use super::{cpu_busy, line, memory_share, memory_used, styled_field};

/// A bar of squares, thick but apart from the rows above and below, as full blocks are not, and in every console
/// font.
const BAR: char = '■';

/// The load of all processors together.
pub(super) fn cpu_total(line: Line, monitor: &Monitor) {
	let shares = cpu_shares(monitor.cpu().total());
	labelled_meter(line, "CPU", &shares, cpu_busy(monitor));
}

/// A bar for each processor, numbered down each column of the grid, then across.
pub(super) fn core_grid(frame: &mut Frame, layout: &Layout, grid: CoreGrid, monitor: &Monitor) {
	let (cores, kinds) = (monitor.cpu().cores(), monitor.core_kinds());
	let earlier = &monitor.earlier().cores;
	let bar_width = grid.cell_width - LABEL_WIDTH - PERCENT_WIDTH;
	for row in 0..grid.rows {
		let mut line = line(frame, layout);
		for column in 0..grid.columns {
			let index = column * grid.rows + row;
			let Some(&load) = cores.get(index) else { break };
			if column > 0 {
				line.repeat(' ', grid.gap_before(column));
			}
			let kind = kinds.of(index);
			core_label(&mut line, index, kind);
			meter(&mut line, bar_width, &core_shares(load, kind));
			percent(&mut line, Change::between(earlier[index], load.busy()));
		}
	}
}

/// The processor's number, with the letter of its kind on processors with cores of two kinds.
fn core_label(line: &mut Line, index: usize, kind: Option<CoreKind>) {
	line.style(DIM);
	let Some(kind) = kind else {
		line.print(format_args!("{index:>width$} ", width = LABEL_WIDTH - 1));
		return;
	};
	let (letter, style) = match kind {
		CoreKind::Performance => ('p', PERFORMANCE_CORE),
		CoreKind::Efficiency => ('e', EFFICIENCY_CORE),
	};
	line.print(format_args!("{index:>width$}", width = LABEL_WIDTH - 2));
	line.style(style);
	line.print(format_args!("{letter} "));
}

/// The memory in use, as a bar and in gigabytes below it.
pub(super) fn memory(frame: &mut Frame, layout: &Layout, monitor: &Monitor) {
	let share = memory_share(monitor);
	let shares = [(share.now as f32, MEMORY_USED)];
	labelled_meter(line(frame, layout), "RAM", &shares, share);
	let mut details = line(frame, layout);
	details.repeat(' ', LABEL_WIDTH);
	let used = memory_used(monitor);
	styled_field(
		&mut details,
		"Used ",
		used.style(ONE_DECIMAL, RESET),
		format_args!("{:.1}", used.now),
	);
	details.style(RESET);
	details.print(format_args!(
		" / {:.1} GB",
		gigabytes(monitor.memory().total)
	));
}

/// A bar across the line between its label and its percentage, of parts stacked in their colours.
fn labelled_meter(mut line: Line, label: &str, shares: &[(f32, &'static str)], whole: Change) {
	line.style(ACCENT);
	line.print(format_args!("{label:<LABEL_WIDTH$}"));
	// The bar's colours set no weight, so the label's bold has to end before it.
	line.style(RESET);
	let bar_width = line.room().saturating_sub(PERCENT_WIDTH);
	meter(&mut line, bar_width, shares);
	percent(&mut line, whole);
}

fn meter(line: &mut Line, width: usize, shares: &[(f32, &'static str)]) {
	let mut filled = 0;
	let mut total = 0.0;
	for &(share, colour) in shares {
		total += share;
		let end = ((total * width as f32).round() as usize).clamp(filled, width);
		line.style(colour);
		line.repeat(BAR, end - filled);
		filled = end;
	}
	line.style(TRACK);
	line.repeat(BAR, width - filled);
}

/// A share in whole percent, in the colour of its change.
fn percent(line: &mut Line, share: Change) {
	line.style(share.style(WHOLE_PERCENT, RESET));
	line.print(format_args!("{:>3.0}%", share.now * 100.0));
}

/// Kernel time first, programs' time after it, as in the CPU history graph.
fn cpu_shares(load: Load) -> [(f32, &'static str); 2] {
	[(load.kernel, KERNEL_TIME), (load.user, USER_TIME)]
}

/// The shares of a processor's bar, darker on an efficiency core.
fn core_shares(load: Load, kind: Option<CoreKind>) -> [(f32, &'static str); 2] {
	match kind {
		Some(CoreKind::Efficiency) => [
			(load.kernel, EFFICIENCY_KERNEL_TIME),
			(load.user, EFFICIENCY_USER_TIME),
		],
		_ => cpu_shares(load),
	}
}
