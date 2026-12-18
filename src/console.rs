//! The console: its own screen with VT sequences, its size and its input.

use std::io;
use std::mem::MaybeUninit;
use std::time::Duration;

use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::System::Console::{
	CONSOLE_MODE, CONSOLE_SCREEN_BUFFER_INFO, DISABLE_NEWLINE_AUTO_RETURN, ENABLE_PROCESSED_OUTPUT,
	ENABLE_VIRTUAL_TERMINAL_PROCESSING, ENABLE_WINDOW_INPUT, GetConsoleMode,
	GetConsoleScreenBufferInfo, GetConsoleWindow, GetStdHandle, INPUT_RECORD, KEY_EVENT,
	ReadConsoleInputW, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetConsoleMode,
	WINDOW_BUFFER_SIZE_EVENT, WriteConsoleW,
};
use windows_sys::Win32::System::Threading::WaitForSingleObject;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
	VIRTUAL_KEY, VK_DOWN, VK_END, VK_HOME, VK_NEXT, VK_PRIOR, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::GetClassNameW;

use crate::win32;

/// Switches to the alternate screen, hides the cursor and turns off line wrapping, so a line never spills over.
const ENTER_SCREEN: &str = "\x1b[?1049h\x1b[?25l\x1b[?7l";
/// Class of the hidden console window of a pseudoconsole.
const PSEUDO_CONSOLE_CLASS: &str = "PseudoConsoleWindow";
/// Undoes `ENTER_SCREEN`.
const LEAVE_SCREEN: &str = "\x1b[?7h\x1b[?25h\x1b[?1049l";

/// Size of the visible part of the console, in character cells.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Size {
	pub width: usize,
	pub height: usize,
}

/// The character of Ctrl+C, which arrives as a key because processed input is off.
pub const CTRL_C: char = '\u{3}';
pub const BACKSPACE: char = '\u{8}';
pub const ENTER: char = '\r';
pub const ESCAPE: char = '\u{1b}';

/// A key that moves the cursor on the process list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Move {
	Up,
	Down,
	PageUp,
	PageDown,
	Home,
	End,
}

/// What the user did while the program waited.
pub enum Input {
	/// A key that types a character, as the constants above for keys that type none.
	Character(char),
	/// A key that moves the cursor on the process list.
	Move(Move),
	Resized,
	Ignored,
}

/// The console the program draws on, given back as it was when dropped.
pub struct Console {
	input: HANDLE,
	output: HANDLE,
	original_input_mode: CONSOLE_MODE,
	original_output_mode: CONSOLE_MODE,
	text: Vec<u16>,
}

impl Console {
	/// Takes over the console: VT output, raw key input with resize events, and the alternate screen.
	pub fn open() -> io::Result<Self> {
		let input = std_handle(STD_INPUT_HANDLE)?;
		let output = std_handle(STD_OUTPUT_HANDLE)?;
		let original_input_mode = mode(input)?;
		let original_output_mode = mode(output)?;
		let mut console = Self {
			input,
			output,
			original_input_mode,
			original_output_mode,
			text: Vec::new(),
		};
		set_mode(
			output,
			ENABLE_PROCESSED_OUTPUT
				| ENABLE_VIRTUAL_TERMINAL_PROCESSING
				| DISABLE_NEWLINE_AUTO_RETURN,
		)?;
		set_mode(input, ENABLE_WINDOW_INPUT)?;
		console.write(ENTER_SCREEN)?;
		Ok(console)
	}

	/// Size of the visible window.
	pub fn size(&self) -> io::Result<Size> {
		let mut info = CONSOLE_SCREEN_BUFFER_INFO::default();
		// SAFETY: `info` is a valid structure for the function to fill.
		win32::check(unsafe { GetConsoleScreenBufferInfo(self.output, &raw mut info) })?;
		let window = info.srWindow;
		Ok(Size {
			width: (window.Right - window.Left + 1) as usize,
			height: (window.Bottom - window.Top + 1) as usize,
		})
	}

	/// Writes text with VT sequences in one console call.
	pub fn write(&mut self, text: &str) -> io::Result<()> {
		self.text.clear();
		self.text.extend(text.encode_utf16());
		let mut written_total = 0;
		while written_total < self.text.len() {
			let rest = &self.text[written_total..];
			let mut written = 0;
			// SAFETY: the pointer and length describe `rest`.
			win32::check(unsafe {
				WriteConsoleW(
					self.output,
					rest.as_ptr(),
					rest.len() as u32,
					&raw mut written,
					std::ptr::null(),
				)
			})?;
			written_total += written as usize;
		}
		Ok(())
	}

	/// Waits for the user, at most `timeout`; `None` when the time ran out first.
	pub fn wait_for_input(&self, timeout: Duration) -> io::Result<Option<Input>> {
		// Rounded up: a wait rounded down would end just before the time and leave the caller to spin through the rest.
		let milliseconds = u32::try_from(timeout.as_micros().div_ceil(1000)).unwrap_or(u32::MAX);
		// SAFETY: the handle is the console input, which is signaled while it holds unread events.
		match unsafe { WaitForSingleObject(self.input, milliseconds) } {
			WAIT_OBJECT_0 => self.read_input().map(Some),
			WAIT_TIMEOUT => Ok(None),
			_ => Err(io::Error::last_os_error()),
		}
	}

	fn read_input(&self) -> io::Result<Input> {
		let mut record = MaybeUninit::<INPUT_RECORD>::uninit();
		let mut read = 0;
		// SAFETY: room for one record is passed, and the function reports how many it wrote.
		win32::check(unsafe {
			ReadConsoleInputW(self.input, record.as_mut_ptr(), 1, &raw mut read)
		})?;
		if read == 0 {
			return Ok(Input::Ignored);
		}
		// SAFETY: the function wrote one record.
		let record = unsafe { record.assume_init() };
		Ok(match u32::from(record.EventType) {
			// SAFETY: the event type says which member of the union the record holds.
			KEY_EVENT => unsafe { key_input(&record) },
			WINDOW_BUFFER_SIZE_EVENT => Input::Resized,
			_ => Input::Ignored,
		})
	}
}

impl Drop for Console {
	fn drop(&mut self) {
		// The console is shared with the shell that started the program, so it gets back its modes even if writing fails.
		let left = self.write(LEAVE_SCREEN);
		let restored = set_mode(self.output, self.original_output_mode)
			.and(set_mode(self.input, self.original_input_mode));
		if let Err(error) = left.and(restored) {
			eprintln!("ctop: could not restore the console: {error}");
		}
	}
}

/// Whether a terminal draws the console through a pseudoconsole, as Windows Terminal, also when Windows hands it a
/// program as the default terminal, and other modern terminals do. Unlike the classic console window, they take
/// characters the font lacks from other fonts.
pub fn is_pseudo_console() -> bool {
	// Windows Terminal says so in the environment of what it starts, which spares loading user32 for the window's
	// class; programs Windows hands it as the default terminal do not get the variable.
	if std::env::var_os("WT_SESSION").is_some() {
		return true;
	}
	// SAFETY: plain query of the process's console window.
	let window = unsafe { GetConsoleWindow() };
	let mut class = [0; PSEUDO_CONSOLE_CLASS.len() + 1];
	// SAFETY: the buffer is `class` with its length; a missing window gives a length of 0.
	let length = unsafe { GetClassNameW(window, class.as_mut_ptr(), class.len() as i32) };
	PSEUDO_CONSOLE_CLASS
		.encode_utf16()
		.eq(class[..length.max(0) as usize].iter().copied())
}

/// # Safety
/// The record must hold a key event.
unsafe fn key_input(record: &INPUT_RECORD) -> Input {
	// SAFETY: the caller guarantees the record holds a key event.
	let key = unsafe { record.Event.KeyEvent };
	if key.bKeyDown == 0 {
		return Input::Ignored;
	}
	// SAFETY: a key event of `ReadConsoleInputW` carries a UTF-16 unit.
	let unit = unsafe { key.uChar.UnicodeChar };
	match char::from_u32(u32::from(unit)).filter(|&character| character != '\0') {
		Some(character) => Input::Character(character),
		None => cursor_move(key.wVirtualKeyCode).map_or(Input::Ignored, Input::Move),
	}
}

/// The cursor move of a key that types no character.
fn cursor_move(key: VIRTUAL_KEY) -> Option<Move> {
	Some(match key {
		VK_UP => Move::Up,
		VK_DOWN => Move::Down,
		VK_PRIOR => Move::PageUp,
		VK_NEXT => Move::PageDown,
		VK_HOME => Move::Home,
		VK_END => Move::End,
		_ => return None,
	})
}

fn std_handle(which: u32) -> io::Result<HANDLE> {
	// SAFETY: plain query of a standard handle.
	let handle = unsafe { GetStdHandle(which) };
	if handle == INVALID_HANDLE_VALUE || handle.is_null() {
		return Err(io::Error::last_os_error());
	}
	Ok(handle)
}

fn mode(handle: HANDLE) -> io::Result<CONSOLE_MODE> {
	let mut mode = 0;
	// SAFETY: plain query of the console mode; fails when the handle is not a console, e.g. redirected.
	win32::check(unsafe { GetConsoleMode(handle, &raw mut mode) }).map_err(|error| {
		io::Error::other(format!(
			"standard input and output must be a console: {error}"
		))
	})?;
	Ok(mode)
}

fn set_mode(handle: HANDLE, mode: CONSOLE_MODE) -> io::Result<()> {
	// SAFETY: plain change of the console mode.
	win32::check(unsafe { SetConsoleMode(handle, mode) })
}
