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
