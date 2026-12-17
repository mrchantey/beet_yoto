//! The plugin registering every route action and reflect type this crate
//! defines, so `main.bsx` resolves them by tag.
use crate::prelude::*;
use beet::prelude::*;

/// This crate's types, registered so an entry resolves them by tag.
#[derive(Default)]
pub struct YotoPlugin;

impl Plugin for YotoPlugin {
	fn build(&self, app: &mut App) {
		app.register_type::<YotoAccount>()
			.register_type::<YotoLogin>()
			.register_type::<FetchCard>()
			.register_type::<PushCard>()
			.register_type::<SearchIcons>();
	}
}
