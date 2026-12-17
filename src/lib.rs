//! Yoto Make Your Own cards from a directory of tracks, see the README.
// the harness main for `cargo test --lib`; cfg gated so a plain build does not
// need the facade's `testing` feature
#[cfg(test)]
beet::test_main!();

mod account;
mod api;
mod card;
mod icons;
mod plugin;

/// Exports the most commonly used items.
pub mod prelude {
	pub use crate::account::*;
	pub use crate::api::*;
	pub use crate::card::*;
	pub use crate::icons::*;
	pub use crate::plugin::*;
}
