//! Yoto's public 16x16 icons, named in a `card.toml` by title or tag rather
//! than by id.
use crate::prelude::*;
use beet::prelude::*;

/// The public icons, looked up by name.
pub struct IconIndex(Vec<PublicIcon>);

/// Search the public icons by title or tag, ie `just cli icons duck`, or
/// list them all with no query.
#[action(exchange)]
#[derive(Debug, Default, Component, Reflect)]
#[reflect(Component, Default)]
pub async fn SearchIcons(
	/// Words of the icon's title or tags, every icon when absent.
	#[param(path, rest)]
	query: Option<SmolStr>,
	cx: ActionContext<RequestParts>,
) -> Result<String> {
	let query = query.unwrap_or_default();
	let api = YotoAccount::resolve(&cx.caller).await?.api().await?;
	let index = IconIndex::new(api.public_icons().await?);
	let found = index.search(&query);
	if found.is_empty() {
		bevybail!("no public icon matches `{query}`");
	}
	found
		.iter()
		.map(|icon| {
			format!(
				"{:<24} {:<40} {}",
				icon.title.as_deref().unwrap_or("-"),
				icon.public_tags.join(", "),
				IconIndex::reference(icon)
			)
		})
		.collect::<Vec<_>>()
		.join("\n")
		.xok()
}

impl IconIndex {
	/// How a `card.toml` names an icon by id, rather than by title or tag.
	pub const ID_PREFIX: &str = "yoto:#";

	pub fn new(icons: Vec<PublicIcon>) -> Self { Self(icons) }

	/// Whether `name` is already an icon id, needing no lookup.
	pub fn is_id(name: &str) -> bool { name.starts_with(Self::ID_PREFIX) }

	/// The `icon16x16` value referencing `icon`.
	pub fn reference(icon: &PublicIcon) -> String {
		format!("{}{}", Self::ID_PREFIX, icon.media_id)
	}

	/// The reference `name` resolves to: an id as is, else the icon titled
	/// `name`, else the first tagged it, case insensitive.
	pub fn resolve(&self, name: &str) -> Result<String> {
		if Self::is_id(name) {
			return name.to_string().xok();
		}
		let titled = || {
			self.0.iter().find(|icon| {
				icon.title
					.as_deref()
					.is_some_and(|title| title.eq_ignore_ascii_case(name))
			})
		};
		let tagged = || {
			self.0.iter().find(|icon| {
				icon.public_tags
					.iter()
					.any(|tag| tag.eq_ignore_ascii_case(name))
			})
		};
		match titled().or_else(tagged) {
			Some(icon) => Self::reference(icon).xok(),
			None => bevybail!(
				"no public icon is titled or tagged `{name}`, search with \
				 `just cli icons {name}`"
			),
		}
	}

	/// The icons whose title or a tag contains `query`, case insensitive,
	/// every icon for an empty query.
	pub fn search(&self, query: &str) -> Vec<&PublicIcon> {
		let query = query.to_lowercase();
		self.0
			.iter()
			.filter(|icon| {
				icon.title
					.iter()
					.chain(&icon.public_tags)
					.any(|text| text.to_lowercase().contains(&query))
			})
			.collect()
	}
}

#[cfg(test)]
mod test {
	use super::*;

	fn icon(media_id: &str, title: &str, tags: &[&str]) -> PublicIcon {
		PublicIcon {
			media_id: media_id.into(),
			title: Some(title.into()),
			public_tags: tags.iter().map(|tag| tag.to_string()).collect(),
		}
	}

	fn index() -> IconIndex {
		IconIndex::new(vec![
			icon("duck", "Duck", &["bird", "animal"]),
			icon("rubber-duck", "Rubber Duck", &["bath", "toy"]),
			icon("bus", "School Bus", &["vehicle", "bus"]),
		])
	}

	/// An id passes through, a title outranks a tag, both case insensitive.
	#[beet::test]
	fn resolves_ids_titles_then_tags() {
		let index = index();
		index.resolve("yoto:#abc").unwrap().xpect_eq("yoto:#abc");
		index.resolve("duck").unwrap().xpect_eq("yoto:#duck");
		index.resolve("Bus").unwrap().xpect_eq("yoto:#bus");
		index.resolve("toy").unwrap().xpect_eq("yoto:#rubber-duck");
		index.resolve("shark").is_err().xpect_true();
	}

	/// A search matches part of a title or tag.
	#[beet::test]
	fn searches_titles_and_tags() {
		let index = index();
		index.search("duck").len().xpect_eq(2);
		index.search("vehic").len().xpect_eq(1);
		index.search("").len().xpect_eq(3);
	}
}
