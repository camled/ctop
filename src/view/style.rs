//! Colours of the drawing, as VT sequences.

/// Colours that appear both alone and as parts of graphs, as the RGB part of a VT sequence, for `concat!`.
macro_rules! rgb {
	(user_time) => {
		"115;201;145"
	};
	(kernel_time) => {
		"224;108;117"
	};
	(memory_used) => {
		"229;192;123"
	};
	// The same hue as memory in use, much darker, because it is as good as free.
	(memory_cached) => {
		"84;73;51"
	};
	(disk_read) => {
		"86;182;194"
	};
	(disk_write) => {
		"97;140;239"
	};
	(network_received) => {
		"198;120;221"
	};
	(network_sent) => {
		"235;150;190"
	};
	(accent) => {
		"97;175;239"
	};
	(header_background) => {
		"40;44;52"
	};
}
pub(super) use rgb;

/// Secondary text: labels, details, units, process ids, thread counts, user names and command lines.
pub const DIM: &str = "\x1b[38;2;128;134;145m";
/// Section labels, keys and the column the list is sorted by.
pub const ACCENT: &str = concat!("\x1b[1;38;2;", rgb!(accent), "m");
/// The unfilled part of a bar or graph, dark enough to read as a track, not as data.
pub const TRACK: &str = "\x1b[22;38;2;58;62;70m";
pub const HEADER: &str = concat!(
	"\x1b[22;48;2;",
	rgb!(header_background),
	";38;2;171;178;191m"
);
pub const SORTED_HEADER: &str = concat!(
	"\x1b[1;48;2;",
	rgb!(header_background),
	";38;2;",
	rgb!(accent),
	"m"
);
/// Text the user types, on the background of the list header.
pub const FIELD: &str = concat!(
	"\x1b[22;48;2;",
	rgb!(header_background),
	";38;2;",
	rgb!(memory_used),
	"m"
);
/// Processor time running programs.
pub const USER_TIME: &str = concat!("\x1b[38;2;", rgb!(user_time), "m");
/// Processor time running the system's kernel and drivers.
pub const KERNEL_TIME: &str = concat!("\x1b[38;2;", rgb!(kernel_time), "m");
pub const MEMORY_USED: &str = concat!("\x1b[38;2;", rgb!(memory_used), "m");
/// Processor time running programs on an efficiency core: the same hue, darker, so those cores read as a group.
pub const EFFICIENCY_USER_TIME: &str = "\x1b[38;2;75;131;94m";
/// Processor time running the kernel on an efficiency core.
pub const EFFICIENCY_KERNEL_TIME: &str = "\x1b[38;2;146;70;76m";
/// The background of the selected process.
pub const SELECTED: &str = "\x1b[48;2;62;68;81m";
/// The name of a process that started since the sample before.
pub const STARTED: &str = concat!("\x1b[38;2;", rgb!(user_time), "m");
/// The name of a process that ended since the sample before, listed once more.
pub const ENDED: &str = concat!("\x1b[38;2;", rgb!(kernel_time), "m");
/// Battery saver, which saves the most energy.
pub const SAVING_POWER_MODE: &str = USER_TIME;
/// Best power efficiency.
pub const EFFICIENT_POWER_MODE: &str = concat!("\x1b[38;2;", rgb!(disk_read), "m");
/// Best performance.
pub const PERFORMANCE_POWER_MODE: &str = MEMORY_USED;
/// The classic High performance plan, which keeps the processor at full clock even when idle.
pub const FULL_SPEED_POWER_MODE: &str = KERNEL_TIME;
/// Game mode and mixed reality, which a game or a headset turns on.
pub const SPECIAL_POWER_MODE: &str = concat!("\x1b[38;2;", rgb!(network_received), "m");
/// Little free space on a drive.
pub const LOW_SPACE: &str = MEMORY_USED;
/// So little free space that the drive may soon be full.
pub const VERY_LOW_SPACE: &str = KERNEL_TIME;
/// A value that shows higher than in the sample before.
pub const RISING: &str = "\x1b[22;38;2;240;145;70m";
/// A value that shows lower than in the sample before.
pub const FALLING: &str = "\x1b[22;38;2;110;155;255m";
/// The letter of a performance core, warm and bold, so those cores stand out in the grid.
pub const PERFORMANCE_CORE: &str = "\x1b[1;38;2;209;154;102m";
/// The letter of an efficiency core, plain but brighter than the dim number before it.
pub const EFFICIENCY_CORE: &str = "\x1b[22;38;2;171;178;191m";
