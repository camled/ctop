//! Colours of values that rose or fell since the sample before, as far as they show, as on a stock ticker.

use std::cmp::Ordering;

use super::style::{FALLING, RISING};

/// The step of a share shown in whole percent.
pub const WHOLE_PERCENT: f64 = 0.01;
/// The step of a number shown with one decimal.
pub const ONE_DECIMAL: f64 = 0.1;
/// The step of a number shown with two decimals.
pub const TWO_DECIMALS: f64 = 0.01;
/// The step of a whole number.
pub const WHOLE: f64 = 1.0;

/// The step of a number shown with as many decimals as given.
pub fn decimal_step(decimals: usize) -> f64 {
	0.1f64.powi(decimals as i32)
}

/// A value in two consecutive samples.
#[derive(Clone, Copy)]
pub struct Change {
	pub before: f64,
	pub now: f64,
}

impl Change {
	/// A value now and in the sample before; steady when there was none.
	pub fn since<T: Into<f64> + Copy>(before: Option<T>, now: T) -> Self {
		Self::between(before.unwrap_or(now), now)
	}

	/// A value in the sample before and now.
	pub fn between<T: Into<f64>>(before: T, now: T) -> Self {
		Self {
			before: before.into(),
			now: now.into(),
		}
	}

	/// The style of the value shown in steps of `step`: rising or falling when what shows of it changed, otherwise
	/// `steady`.
	pub fn style(self, step: f64, steady: &'static str) -> &'static str {
		let shown = |value: f64| (value / step).round();
		match shown(self.now).total_cmp(&shown(self.before)) {
			Ordering::Greater => RISING,
			Ordering::Less => FALLING,
			Ordering::Equal => steady,
		}
	}
}

#[cfg(test)]
mod tests {
	use super::*;

	const STEADY: &str = "steady";

	fn style(before: f64, now: f64) -> &'static str {
		Change { before, now }.style(ONE_DECIMAL, STEADY)
	}

	#[test]
	fn value_that_shows_higher_rises_and_lower_falls() {
		assert_eq!(style(1.0, 1.2), RISING);
		assert_eq!(style(1.2, 1.0), FALLING);
	}

	#[test]
	fn change_too_small_to_show_is_steady() {
		assert_eq!(style(1.01, 1.04), STEADY);
	}
}
