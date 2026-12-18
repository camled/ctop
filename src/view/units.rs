//! Amounts and rates of bytes in the units people read.

use std::fmt;

use super::trend::decimal_step;

pub const GIGABYTE: f64 = (1u64 << 30) as f64;
pub const MEGABYTE: f64 = (1u64 << 20) as f64;
pub const KILOBYTE: f64 = (1u64 << 10) as f64;

/// The unit that suits an amount of bytes: its divisor and its name.
pub fn byte_unit(bytes: f64) -> (f64, &'static str) {
	if bytes >= GIGABYTE {
		(GIGABYTE, "GB")
	} else if bytes >= MEGABYTE {
		(MEGABYTE, "MB")
	} else {
		(KILOBYTE, "KB")
	}
}

pub fn gigabytes(bytes: u64) -> f64 {
	bytes as f64 / GIGABYTE
}

/// A rate in a unit, at most 4 characters wide, as `9.9` or `1023`, so a traffic caption fits a narrow graph.
#[derive(Clone, Copy)]
pub struct Rate(pub f64);

impl Rate {
	/// The smallest change that shows, in the rate's unit.
	pub fn step(self) -> f64 {
		decimal_step(self.decimals())
	}

	fn decimals(self) -> usize {
		usize::from(self.0 < 9.95)
	}
}

impl fmt::Display for Rate {
	fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
		let decimals = self.decimals();
		write!(formatter, "{:.decimals$}", self.0)
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn rate_has_a_decimal_only_below_ten() {
		assert_eq!(Rate(9.94).to_string(), "9.9");
		assert_eq!(Rate(9.96).to_string(), "10");
		assert_eq!(Rate(1023.9).to_string(), "1024");
	}
}
