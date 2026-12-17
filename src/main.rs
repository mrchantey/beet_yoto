//! This package's beet binary: the stock runner plus [`YotoPlugin`], since
//! `main.bsx` declares routes no stock beet build can resolve.
//!
//! ```sh
//! just cli --help
//! ```
use beet::prelude::*;
use beet_yoto::prelude::*;

fn main() -> AppExit {
	App::new()
		.add_plugins((
			BeetPlugins,
			YotoPlugin,
			LaunchPlugin,
			// this binary's compiled surface, spawned before the entry loads so
			// its `<RequireCfg/>` verifies against it
			|app: &mut App| {
				app.world_mut()
					.spawn(crate_registration!().with_skip_prefix());
			},
		))
		.run()
}
