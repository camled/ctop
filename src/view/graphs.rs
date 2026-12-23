//! History graphs of two stacked parts, drawn with blocks that fill a cell from the bottom, under captions of what
//! they show now.

use std::array;

use crate::console;
use crate::history::{CAPACITY, History};
use crate::layout::{HISTORY_GAP, HISTORY_GRAPHS, HISTORY_ROWS, HistoryGrid, Layout};
use crate::monitor::Monitor;
use crate::screen::{Frame, Line, RESET};
use crate::traffic::Throughput;

use super::style::{ACCENT, DIM, TRACK, rgb};
use super::trend::{Change, ONE_DECIMAL, TWO_DECIMALS, WHOLE_PERCENT};
use super::units::{MEGABYTE, Rate, byte_unit, gigabytes};
use super::{cpu_busy, line, memory_share, memory_used};

/// A traffic graph never gets a scale below this, in bytes per second, so a trickle stays near the bottom.
const MIN_TRAFFIC_SCALE: f32 = MEGABYTE as f32;

/// The widest caption of the CPU graph; in a narrower graph it leaves the power out.
const CPU_CAPTION_WIDTH: usize = "CPU 100% 5.00 GHz 100 W".len();

/// Styles of a graph of two stacked parts.
struct GraphColours {
	lower: &'static str,
	upper: &'static str,
	/// The lower part in front of the upper one, for a cell where the lower part ends inside the full upper part.
	lower_on_upper: &'static str,
}

impl GraphColours {
	fn style(&self, paint: Paint) -> &'static str {
		match paint {
			Paint::Lower => self.lower,
			Paint::Upper => self.upper,
			Paint::LowerOnUpper => self.lower_on_upper,
		}
	}
}

/// Styles of a graph of two stacked parts, from the colours of the lower and the upper part.
macro_rules! graph_colours {
	($lower:ident, $upper:ident) => {
		GraphColours {
			lower: concat!("\x1b[49;38;2;", rgb!($lower), "m"),
			upper: concat!("\x1b[49;38;2;", rgb!($upper), "m"),
			lower_on_upper: concat!("\x1b[38;2;", rgb!($lower), ";48;2;", rgb!($upper), "m"),
		}
	};
}
/// Kernel time at the bottom of the CPU graph, programs' time above it.
const CPU_GRAPH: GraphColours = graph_colours!(kernel_time, user_time);
/// Memory in use at the bottom of the memory graph, cached memory above it.
const MEMORY_GRAPH: GraphColours = graph_colours!(memory_used, memory_cached);
/// Reading at the bottom of the disk graph, writing above it.
const DISK_GRAPH: GraphColours = graph_colours!(disk_read, disk_write);
/// Receiving at the bottom of the network graph, sending above it.
const NETWORK_GRAPH: GraphColours = graph_colours!(network_received, network_sent);

/// How to paint one cell of a graph.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Paint {
	Lower,
	Upper,
	LowerOnUpper,
}

/// What a history graph shows.
#[derive(Clone, Copy)]
enum Chart {
	Cpu,
	Memory,
	Disk,
	Network,
}

/// The graphs in the order they go, left to right, then band by band.
const CHARTS: [Chart; HISTORY_GRAPHS] = [Chart::Cpu, Chart::Memory, Chart::Disk, Chart::Network];

impl Chart {
	fn history(self, monitor: &Monitor) -> &History {
		let histories = monitor.histories();
		match self {
			Self::Cpu => &histories.cpu,
			Self::Memory => &histories.memory,
			Self::Disk => &histories.disk,
			Self::Network => &histories.network,
		}
	}

	fn colours(self) -> &'static GraphColours {
		match self {
			Self::Cpu => &CPU_GRAPH,
			Self::Memory => &MEMORY_GRAPH,
			Self::Disk => &DISK_GRAPH,
			Self::Network => &NETWORK_GRAPH,
		}
	}

	/// The least the top of the graph stands for: the whole of a share, or a rate that keeps a trickle of traffic
	/// near the bottom. A graph of more traffic scales to its largest sample, so it uses all its height.
	fn least_scale(self) -> f32 {
		match self {
			Self::Cpu | Self::Memory => 1.0,
			Self::Disk | Self::Network => MIN_TRAFFIC_SCALE,
		}
	}

	/// The graph's name and what it shows now.
	fn caption(self, line: &mut Line, monitor: &Monitor) {
		line.style(ACCENT);
		let earlier = monitor.earlier();
		match self {
			Self::Cpu => {
				let has_room_for_power = line.room() >= CPU_CAPTION_WIDTH;
				line.text("CPU");
				share(line, cpu_busy(monitor));
				clock(line, monitor);
				if has_room_for_power {
					power(line, monitor);
				}
			}
			Self::Memory => {
				line.text("RAM");
				share(line, memory_share(monitor));
				let used = memory_used(monitor);
				line.style(used.style(ONE_DECIMAL, DIM));
				line.print(format_args!(" {:.1}", used.now));
				line.style(DIM);
				line.print(format_args!("/{:.1} GB", gigabytes(monitor.memory().total)));
			}
			Self::Disk => {
				line.text("Disk");
				traffic_caption(line, monitor.disk(), earlier.disk, &DISK_GRAPH);
			}
			Self::Network => {
				line.text("Net");
				traffic_caption(line, monitor.network(), earlier.network, &NETWORK_GRAPH);
			}
		}
	}
}

/// Characters that fill a cell from the bottom a step at a time, the last one whole.
#[derive(Clone, Copy)]
pub struct Blocks(&'static [char]);

impl Blocks {
	/// Eighths, for fine graphs. Console fonts lack them, but modern terminals take them from another font.
	const EIGHTHS: Self = Self(&['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█']);
	/// Halves, which every console font has.
	const HALVES: Self = Self(&['▄', '█']);

	/// Eighths where a pseudoconsole terminal finds them in another font, halves in the classic console window.
	pub fn for_terminal() -> Self {
		if console::is_pseudo_console() {
			Self::EIGHTHS
		} else {
			Self::HALVES
		}
	}

	fn steps(self) -> usize {
		self.0.len()
	}

	/// Height of a share in the graph, in steps.
	fn level(self, share: f32) -> u8 {
		(share.clamp(0.0, 1.0) * (HISTORY_ROWS * self.steps()) as f32).round() as u8
	}

	/// The character and paint of the cell whose bottom is `below` steps up, for a lower part and a whole as high as
	/// given. A cell holds two colours only as text over background, so the lower part is exact where the whole
	/// fills the cell; in the cell at the top of the whole, the part that fills more of it gives the colour.
	fn stacked_cell(self, lower: usize, whole: usize, below: usize) -> (char, Paint) {
		let steps = self.steps();
		let whole = whole.saturating_sub(below).min(steps);
		let lower = lower.saturating_sub(below).min(steps);
		match (lower, whole) {
			(_, 0) => (' ', Paint::Lower),
			(lower, whole) if lower == whole => (self.0[whole - 1], Paint::Lower),
			(0, whole) => (self.0[whole - 1], Paint::Upper),
			(lower, whole) if whole == steps => (self.0[lower - 1], Paint::LowerOnUpper),
			(lower, whole) if lower * 2 >= whole => (self.0[whole - 1], Paint::Lower),
			(_, whole) => (self.0[whole - 1], Paint::Upper),
		}
	}
}

/// The graphs in bands, each band a caption line above the graphs.
pub(super) fn history(
	frame: &mut Frame,
	layout: &Layout,
	grid: HistoryGrid,
	monitor: &Monitor,
	blocks: Blocks,
) {
	for (band, charts) in CHARTS.chunks(grid.columns).take(grid.bands).enumerate() {
		if band > 0 {
			frame.line(0);
		}
		let graphs: [Option<Graph>; HISTORY_GRAPHS] = array::from_fn(|column| {
			let chart = *charts.get(column)?;
			Some(Graph::new(
				chart,
				grid.graph_width(layout.width, column),
				monitor,
				blocks,
			))
		});
		across(&mut line(frame, layout), &graphs, |line, graph| {
			line.cell(graph.width, |line| graph.chart.caption(line, monitor));
		});
		for row in 0..HISTORY_ROWS {
			across(&mut line(frame, layout), &graphs, |line, graph| {
				graph.draw_row(line, row);
			});
		}
	}
}

/// Draws each graph of a band into the line, left to right, with the gap between them.
fn across(line: &mut Line, graphs: &[Option<Graph>], mut draw: impl FnMut(&mut Line, &Graph)) {
	for (column, graph) in graphs.iter().flatten().enumerate() {
		if column > 0 {
			line.repeat(' ', HISTORY_GAP);
		}
		draw(line, graph);
	}
}

/// A share in percent, in the colour of its change, leaving the line dim for the details after it.
fn share(line: &mut Line, share: Change) {
	line.style(share.style(WHOLE_PERCENT, RESET));
	line.print(format_args!(" {:.0}%", share.now * 100.0));
	line.style(DIM);
}

/// The average clock speed of the processors, when the system counts it.
fn clock(line: &mut Line, monitor: &Monitor) {
	let Some(megahertz) = monitor.megahertz() else {
		return;
	};
	let gigahertz = |megahertz: f32| f64::from(megahertz) / 1000.0;
	let gigahertz = Change::since(
		monitor.earlier().megahertz.map(gigahertz),
		gigahertz(megahertz),
	);
	line.style(gigahertz.style(TWO_DECIMALS, DIM));
	line.print(format_args!(" {:.2}", gigahertz.now));
	line.style(DIM);
	line.text(" GHz");
}

/// The power the processors draw, when the system measures it.
fn power(line: &mut Line, monitor: &Monitor) {
	let Some(watts) = monitor.watts() else {
		return;
	};
	let rate = Rate(watts.into());
	let before = monitor.earlier().watts.unwrap_or(watts);
	line.style(rate_style(before.into(), rate, DIM));
	line.print(format_args!(" {rate}"));
	line.style(DIM);
	line.text(" W");
}

/// Traffic in and out after arrows, in down, out up, in the colours of their parts of the graph; a rate that changed
/// takes the colour of its change, but its arrow keeps the colour of its part.
fn traffic_caption(
	line: &mut Line,
	throughput: Throughput,
	earlier: Throughput,
	colours: &GraphColours,
) {
	let (divisor, unit) = byte_unit(f64::from(throughput.incoming.max(throughput.outgoing)));
	let in_unit = |bytes: f32| f64::from(bytes) / divisor;
	let incoming = Rate(in_unit(throughput.incoming));
	let outgoing = Rate(in_unit(throughput.outgoing));
	let parts = [
		(" ↓", incoming, earlier.incoming, colours.lower),
		(" ↑", outgoing, earlier.outgoing, colours.upper),
	];
	for (arrow, rate, before, colour) in parts {
		line.style(colour);
		line.text(arrow);
		line.style(rate_style(in_unit(before), rate, colour));
		line.print(format_args!("{rate}"));
	}
	line.style(DIM);
	line.print(format_args!(" {unit}/s"));
}

/// The style of a rate by how what shows of it changed since `before`, in the same unit.
fn rate_style(before: f64, rate: Rate, steady: &'static str) -> &'static str {
	Change::between(before, rate.0).style(rate.step(), steady)
}

/// A history graph `width` cells wide, the newest sample at the right, with the levels of its samples worked out once
/// for all its rows.
struct Graph {
	chart: Chart,
	width: usize,
	blocks: Blocks,
	/// Heights of the lower part and the whole of each sample shown, in steps of `blocks`, oldest first.
	levels: [(u8, u8); CAPACITY],
	samples: usize,
}

impl Graph {
	fn new(chart: Chart, width: usize, monitor: &Monitor, blocks: Blocks) -> Self {
		let history = chart.history(monitor);
		let scale = history
			.latest(width)
			.map(|sample| sample.whole)
			.fold(chart.least_scale(), f32::max);
		let mut levels = [(0, 0); CAPACITY];
		let mut samples = 0;
		for (levels, sample) in levels.iter_mut().zip(history.latest(width)) {
			// Every sample keeps at least the lowest level, so the graph's baseline shows.
			let whole = blocks.level(sample.whole / scale).max(1);
			*levels = (blocks.level(sample.lower / scale).min(whole), whole);
			samples += 1;
		}
		Self {
			chart,
			width,
			blocks,
			levels,
			samples,
		}
	}

	/// One row of the graph, `row` counted from the top.
	fn draw_row(&self, line: &mut Line, row: usize) {
		let below = (HISTORY_ROWS - 1 - row) * self.blocks.steps();
		let missing = self.width.saturating_sub(self.samples);
		if missing > 0 {
			line.style(TRACK);
			let baseline = if row + 1 == HISTORY_ROWS {
				self.blocks.0[0]
			} else {
				' '
			};
			line.repeat(baseline, missing);
		}
		let colours = self.chart.colours();
		for &(lower, whole) in &self.levels[..self.samples] {
			let (character, paint) = self.blocks.stacked_cell(lower.into(), whole.into(), below);
			line.style(colours.style(paint));
			line.repeat(character, 1);
		}
		line.style(RESET);
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::layout::MIN_GRAPH_WIDTH;

	#[test]
	fn widest_traffic_caption_fits_the_narrowest_graph() {
		let mut frame = Frame::default();
		let mut line = frame.line(2 * MIN_GRAPH_WIDTH);
		line.text("Net");

		traffic_caption(
			&mut line,
			Throughput {
				incoming: 1023.9 * MEGABYTE as f32,
				outgoing: 1023.9 * MEGABYTE as f32,
			},
			Throughput::default(),
			&NETWORK_GRAPH,
		);

		assert!(2 * MIN_GRAPH_WIDTH - line.room() <= MIN_GRAPH_WIDTH);
	}

	#[test]
	fn cell_above_the_whole_is_empty() {
		assert_eq!(Blocks::EIGHTHS.stacked_cell(3, 5, 8), (' ', Paint::Lower));
	}

	#[test]
	fn cell_inside_the_lower_part_has_its_colour() {
		assert_eq!(Blocks::EIGHTHS.stacked_cell(12, 20, 0), ('█', Paint::Lower));
	}

	#[test]
	fn cell_where_the_lower_part_ends_in_a_full_upper_part_shows_both() {
		assert_eq!(
			Blocks::EIGHTHS.stacked_cell(11, 20, 8),
			('▃', Paint::LowerOnUpper)
		);
	}

	#[test]
	fn cell_above_the_lower_part_has_the_upper_colour() {
		assert_eq!(Blocks::EIGHTHS.stacked_cell(5, 14, 8), ('▆', Paint::Upper));
	}

	#[test]
	fn half_blocks_fill_a_cell_in_two_steps() {
		assert_eq!(Blocks::HALVES.stacked_cell(3, 3, 2), ('▄', Paint::Lower));
		assert_eq!(Blocks::HALVES.stacked_cell(4, 4, 2), ('█', Paint::Lower));
	}

	#[test]
	fn top_cell_with_both_parts_takes_the_colour_of_the_larger() {
		assert_eq!(Blocks::EIGHTHS.stacked_cell(14, 15, 8), ('▇', Paint::Lower));
		assert_eq!(Blocks::EIGHTHS.stacked_cell(9, 15, 8), ('▇', Paint::Upper));
	}
}
