//! Where everything goes for a given console size.

use crate::console::Size;

/// Width of a bar's label, as `CPU ` or ` 12 `; every bar, of a processor or of the CPU and memory when there is no
/// room for the history, starts after it, so all bars start in one column.
pub const LABEL_WIDTH: usize = 4;
/// Width of the percentage after a bar, as `100%`, which alone touches the bar; every bar ends before it, so all bars
/// end in one column.
pub const PERCENT_WIDTH: usize = 4;
/// Cells between neighbouring processor bars.
pub const CORE_GAP: usize = 3;
/// A processor bar narrower than this says too little, so the grid gets more rows instead.
const MIN_CORE_BAR: usize = 8;

/// Rows of a history graph; each row shows 8 levels, so the graph has 32.
pub const HISTORY_ROWS: usize = 4;
/// Rows of the history: a caption line above the graphs.
const HISTORY_HEIGHT: usize = 1 + HISTORY_ROWS;
/// Cells between neighbouring history graphs.
pub const HISTORY_GAP: usize = 3;
/// History graphs: CPU, memory, disk and network.
pub const HISTORY_GRAPHS: usize = 4;
/// All graphs go in one row only when each gets this wide, so its caption fits; otherwise they go in rows of two.
pub const MIN_GRAPH_WIDTH: usize = 21;

/// Lines of the CPU and memory bars with the memory details, shown when the history graphs, which show the same, do not
/// fit.
const BAR_ROWS: usize = 3;
/// Lines that are always there: the bars or the history in their place, and the system line.
const SUMMARY_ROWS: usize = BAR_ROWS + 1;
/// Process rows kept before the processor grid, the spacing and the key help get any room.
const MIN_PROCESS_ROWS: usize = 3;
/// Rows of the key help: an empty line above it and the help itself, on the last line of the console.
const KEY_HELP_HEIGHT: usize = 2;

/// Width of the process id column.
pub const PID_WIDTH: usize = 7;
/// Width of the CPU column, with the space before it.
pub const CPU_WIDTH: usize = 7;
/// Width of the memory column, with the space before it.
pub const MEMORY_WIDTH: usize = 10;
/// Width of the disk column, with the space before it, as ` 123.4 MB/s`.
pub const DISK_WIDTH: usize = 12;
/// Width of the thread count column, with the space before it: up to five digits, under the short header `Thrds`.
pub const THREADS_WIDTH: usize = 6;
/// Width of a user name: most fit, longer ones are cut.
pub const USER_NAME_WIDTH: usize = 10;
/// Width of the user column, with the gap before it.
pub const USER_WIDTH: usize = USER_GAP + USER_NAME_WIDTH;
/// Cells between the thread count and the user name, which starts at the left.
pub const USER_GAP: usize = 2;
/// Cells between the process id and the name.
pub const NAME_GAP: usize = 2;
/// The process id with the gap after it, which goes with it when the id is left out.
const PID_COLUMN: usize = PID_WIDTH + NAME_GAP;
/// Without the command line the name takes the rest, but other columns give way before it gets narrower than this.
const MIN_NAME_WIDTH: usize = 16;
/// Width of the name when the command line follows it and takes the rest.
const NAME_BESIDE_COMMAND_LINE: usize = 24;
/// Cells between the name and the command line.
pub const COMMAND_LINE_GAP: usize = 2;
/// The command line is the first column to go, as soon as it would get narrower than this.
const MIN_COMMAND_LINE_WIDTH: usize = 24;

/// The processor bars, numbered down each column, then across, all cells of one width, filling the whole width.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CoreGrid {
	pub columns: usize,
	pub rows: usize,
	pub cell_width: usize,
	/// What equal cells leave of the width, fewer cells than there are gaps, one more in each of the first gaps.
	widened_gaps: usize,
}

impl CoreGrid {
	/// Cells between the column and the one before it.
	pub fn gap_before(self, column: usize) -> usize {
		CORE_GAP + usize::from(column <= self.widened_gaps)
	}
}

/// Empty lines before the system line and before the process list, given only as far as the height allows.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Spacing {
	pub before_system: bool,
	pub before_processes: bool,
}

/// What shows the CPU and memory load: graphs over time when they fit, otherwise bars. Each part gets an empty line
/// before it only as far as the height allows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Summary {
	/// The CPU bar above the processor grid, the memory bar with its details below it.
	Bars {
		space_before_cores: bool,
		space_before_memory: bool,
	},
	/// The graphs below the processor grid, with the CPU and memory load in their captions.
	History {
		grid: HistoryGrid,
		space_before: bool,
	},
}

/// History graphs in bands of `columns` graphs, each band a caption line above the graphs; an empty line comes before
/// every band but the first.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct HistoryGrid {
	pub columns: usize,
	pub bands: usize,
}

impl HistoryGrid {
	/// Width of the graph in the column, for history `width` wide; the last graph takes what division leaves.
	pub fn graph_width(self, width: usize, column: usize) -> usize {
		let graph = (width + HISTORY_GAP) / self.columns - HISTORY_GAP;
		if column + 1 == self.columns {
			width - (self.columns - 1) * (graph + HISTORY_GAP)
		} else {
			graph
		}
	}

	/// Samples every graph shows: as many as the narrowest graph, the first, has cells.
	pub fn samples(self, width: usize) -> usize {
		self.graph_width(width, 0)
	}
}

/// Columns of the process list, in this order: the id, the name, the numbers, the user and the command line; the
/// name and the CPU share are always there.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ProcessColumns {
	pub pid: bool,
	pub memory: bool,
	pub disk: bool,
	pub threads: bool,
	pub user: bool,
	pub name_width: usize,
	/// 0 leaves the command line out.
	pub command_line_width: usize,
}

/// The arrangement of one frame.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Layout {
	/// Width of everything: the whole console.
	pub width: usize,
	pub height: usize,
	pub core_grid: Option<CoreGrid>,
	pub summary: Summary,
	pub spacing: Spacing,
	/// The key help sits on the last line of the console, below an empty line.
	pub key_help: bool,
	/// Rows for processes, below the header of the list, filling what the rest leaves; 0 leaves out the header too.
	pub process_rows: usize,
	pub process_columns: ProcessColumns,
}

impl Layout {
	/// Arranges a frame for the console size and the number of processors.
	pub fn new(size: Size, processors: usize) -> Self {
		let mut free = size
			.height
			.saturating_sub(SUMMARY_ROWS + 1 + MIN_PROCESS_ROWS);
		let core_grid = core_grid(size.width, processors).filter(|grid| grid.rows <= free);
		free -= core_grid.map_or(0, |grid| grid.rows);
		let mut take_rows = |rows: usize| {
			let granted = free >= rows;
			if granted {
				free -= rows;
			}
			granted
		};
		let width = size.width;
		let columns = history_columns(width);
		// The history takes the place of the bars, so it costs only the rows it has more.
		let history = take_rows(HISTORY_HEIGHT - BAR_ROWS);
		let before_processes = take_rows(1);
		let space_before_cores = core_grid.is_some() && !history && take_rows(1);
		let space_before_memory = !history && take_rows(1);
		let space_before_history = history && core_grid.is_some() && take_rows(1);
		let spacing = Spacing {
			before_system: take_rows(1),
			before_processes,
		};
		let key_help = take_rows(KEY_HELP_HEIGHT);
		let second_band = history && columns < HISTORY_GRAPHS && take_rows(1 + HISTORY_HEIGHT);
		let summary = if history {
			Summary::History {
				grid: HistoryGrid {
					columns,
					bands: 1 + usize::from(second_band),
				},
				space_before: space_before_history,
			}
		} else {
			Summary::Bars {
				space_before_cores,
				space_before_memory,
			}
		};
		let process_rows = size
			.height
			.saturating_sub(SUMMARY_ROWS + 1)
			.min(MIN_PROCESS_ROWS)
			+ free;
		Self {
			width,
			height: size.height,
			core_grid,
			summary,
			spacing,
			key_help,
			process_rows,
			process_columns: process_columns(width),
		}
	}
}

fn core_grid(width: usize, processors: usize) -> Option<CoreGrid> {
	let min_cell = LABEL_WIDTH + MIN_CORE_BAR + PERCENT_WIDTH;
	let fitting = (width + CORE_GAP) / (min_cell + CORE_GAP);
	if processors == 0 || fitting == 0 {
		return None;
	}
	let rows = processors.div_ceil(fitting);
	// As few columns as the rows need, so the last column is not left nearly empty.
	let columns = processors.div_ceil(rows);
	let cells = width - CORE_GAP * (columns - 1);
	Some(CoreGrid {
		columns,
		rows,
		cell_width: cells / columns,
		widened_gaps: cells % columns,
	})
}

fn history_columns(width: usize) -> usize {
	if width + HISTORY_GAP >= HISTORY_GRAPHS * (MIN_GRAPH_WIDTH + HISTORY_GAP) {
		HISTORY_GRAPHS
	} else {
		HISTORY_GRAPHS / 2
	}
}

fn process_columns(width: usize) -> ProcessColumns {
	let fits = |numbers: usize| width >= CPU_WIDTH + numbers + MIN_NAME_WIDTH;
	let user = fits(PID_COLUMN + MEMORY_WIDTH + DISK_WIDTH + THREADS_WIDTH + USER_WIDTH);
	let threads = fits(PID_COLUMN + MEMORY_WIDTH + DISK_WIDTH + THREADS_WIDTH);
	let pid = fits(PID_COLUMN + MEMORY_WIDTH + DISK_WIDTH);
	let disk = fits(MEMORY_WIDTH + DISK_WIDTH);
	let memory = fits(MEMORY_WIDTH);
	let numbers = usize::from(pid) * PID_COLUMN
		+ usize::from(memory) * MEMORY_WIDTH
		+ usize::from(disk) * DISK_WIDTH
		+ usize::from(threads) * THREADS_WIDTH
		+ usize::from(user) * USER_WIDTH;
	let rest = width.saturating_sub(CPU_WIDTH + numbers);
	let command_line_width = rest.saturating_sub(NAME_BESIDE_COMMAND_LINE + COMMAND_LINE_GAP);
	let command_line = user && command_line_width >= MIN_COMMAND_LINE_WIDTH;
	ProcessColumns {
		pid,
		memory,
		disk,
		threads,
		user,
		name_width: if command_line {
			NAME_BESIDE_COMMAND_LINE
		} else {
			rest
		},
		command_line_width: if command_line { command_line_width } else { 0 },
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	const PROCESSORS: usize = 24;

	fn layout(width: usize, height: usize) -> Layout {
		Layout::new(Size { width, height }, PROCESSORS)
	}

	fn history_grid(layout: Layout) -> Option<HistoryGrid> {
		match layout.summary {
			Summary::History { grid, .. } => Some(grid),
			Summary::Bars { .. } => None,
		}
	}

	#[test]
	fn wide_console_puts_processors_in_few_rows_of_equal_columns() {
		let grid = layout(160, 50).core_grid.unwrap();

		assert_eq!(
			grid,
			CoreGrid {
				columns: 8,
				rows: 3,
				cell_width: 17,
				widened_gaps: 3
			}
		);
	}

	#[test]
	fn processor_grid_fills_the_console_width_with_gaps_of_three_or_four() {
		for width in 100..=200 {
			let layout = layout(width, 50);
			let grid = layout.core_grid.unwrap();
			let gaps: Vec<_> = (1..grid.columns)
				.map(|column| grid.gap_before(column))
				.collect();

			assert_eq!(layout.width, width);
			assert_eq!(
				grid.columns * grid.cell_width + gaps.iter().sum::<usize>(),
				layout.width
			);
			assert!(
				gaps.iter()
					.all(|gap| (CORE_GAP..=CORE_GAP + 1).contains(gap))
			);
		}
	}

	#[test]
	fn narrow_console_puts_processors_in_one_column() {
		let grid = layout(30, 60).core_grid.unwrap();

		assert_eq!((grid.columns, grid.rows), (1, PROCESSORS));
	}

	#[test]
	fn processors_fill_the_last_column_nearly_as_much_as_the_others() {
		let grid = core_grid(100, 10).unwrap();

		assert_eq!((grid.columns, grid.rows), (5, 2));
	}

	#[test]
	fn tall_console_shows_history_spaces_the_parts_and_fills_the_rest_with_processes() {
		let layout = layout(160, 50);

		assert_eq!(
			layout.summary,
			Summary::History {
				grid: HistoryGrid {
					columns: HISTORY_GRAPHS,
					bands: 1
				},
				space_before: true
			}
		);
		assert_eq!(
			layout.spacing,
			Spacing {
				before_system: true,
				before_processes: true
			}
		);
		assert!(layout.key_help);
		let rows_above_list = 3 + HISTORY_HEIGHT + 1 + 3 + 1;
		assert_eq!(layout.process_rows, 50 - rows_above_list - KEY_HELP_HEIGHT);
	}

	#[test]
	fn low_console_keeps_the_minimum_of_processes_before_the_grid_history_and_spacing() {
		let layout = layout(160, 9);

		assert_eq!(
			(
				layout.core_grid,
				layout.summary,
				layout.spacing.before_processes
			),
			(
				None,
				Summary::Bars {
					space_before_cores: false,
					space_before_memory: false
				},
				true
			)
		);
		assert_eq!(layout.process_rows, MIN_PROCESS_ROWS);
	}

	#[test]
	fn history_comes_before_spacing_when_rows_are_few() {
		let layout = layout(160, 8 + 3 + HISTORY_HEIGHT - BAR_ROWS);

		assert!(layout.core_grid.is_some());
		assert!(matches!(
			layout.summary,
			Summary::History {
				space_before: false,
				..
			}
		));
		assert_eq!(layout.spacing, Spacing::default());
	}

	#[test]
	fn narrow_console_puts_graphs_in_two_bands_of_two_when_rows_allow() {
		let grid = |height| history_grid(layout(80, height)).unwrap();

		assert_eq!(
			grid(60),
			HistoryGrid {
				columns: 2,
				bands: 2
			}
		);
		assert_eq!(grid(24).bands, 1);
	}

	#[test]
	fn graphs_fill_the_width_with_gaps_between_them() {
		let grid = HistoryGrid {
			columns: 4,
			bands: 1,
		};

		let widths: Vec<_> = (0..4).map(|column| grid.graph_width(118, column)).collect();

		assert_eq!(widths, [27, 27, 27, 28]);
		assert_eq!(widths.iter().sum::<usize>() + 3 * HISTORY_GAP, 118);
	}

	#[test]
	fn console_too_low_for_the_history_keeps_the_bars() {
		let layout = layout(160, 8 + 3 + HISTORY_HEIGHT - BAR_ROWS - 1);

		assert_eq!(history_grid(layout), None);
		assert!(layout.core_grid.is_some() && layout.spacing.before_processes);
	}

	#[test]
	fn console_lower_than_the_summary_has_no_process_list() {
		assert_eq!(layout(160, 2).process_rows, 0);
	}

	/// Width at which every column but the command line fits, the name at its minimum.
	const ALL_NUMBERS: usize =
		CPU_WIDTH + PID_COLUMN + MEMORY_WIDTH + DISK_WIDTH + THREADS_WIDTH + USER_WIDTH;

	#[test]
	fn wide_list_has_every_column_and_gives_the_rest_to_the_command_line() {
		let columns = process_columns(120);

		assert!(columns.pid && columns.memory && columns.disk && columns.threads && columns.user);
		assert_eq!(columns.name_width, NAME_BESIDE_COMMAND_LINE);
		assert_eq!(
			columns.command_line_width,
			120 - ALL_NUMBERS - NAME_BESIDE_COMMAND_LINE - COMMAND_LINE_GAP
		);
	}

	#[test]
	fn narrowing_list_drops_the_command_line_first_and_gives_its_room_to_the_name() {
		let narrowest =
			ALL_NUMBERS + NAME_BESIDE_COMMAND_LINE + COMMAND_LINE_GAP + MIN_COMMAND_LINE_WIDTH;

		assert!(process_columns(narrowest).command_line_width > 0);
		let narrower = process_columns(narrowest - 1);
		assert_eq!(
			(
				narrower.command_line_width,
				narrower.name_width,
				narrower.user
			),
			(0, narrowest - 1 - ALL_NUMBERS, true)
		);
	}

	#[test]
	fn narrowing_list_then_drops_user_threads_pid_disk_and_memory() {
		let full = ALL_NUMBERS + MIN_NAME_WIDTH;
		let shown = |width| {
			let columns = process_columns(width);
			(
				columns.user,
				columns.threads,
				columns.pid,
				columns.disk,
				columns.memory,
			)
		};
		let without_user = full - USER_WIDTH;

		assert_eq!(shown(full), (true, true, true, true, true));
		assert_eq!(shown(full - 1), (false, true, true, true, true));
		assert_eq!(shown(without_user - 1), (false, false, true, true, true));
		assert_eq!(
			shown(without_user - THREADS_WIDTH - 1),
			(false, false, false, true, true)
		);
		assert_eq!(
			shown(without_user - THREADS_WIDTH - PID_COLUMN - 1),
			(false, false, false, false, true)
		);
		assert_eq!(
			shown(without_user - THREADS_WIDTH - PID_COLUMN - DISK_WIDTH - 1),
			(false, false, false, false, false)
		);
	}
}
