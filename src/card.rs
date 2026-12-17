//! A card directory: a `card.toml` describing the playlist, and an `audio/`
//! folder holding one file per track named by its number, ie `01.m4a`.
use crate::prelude::*;
use beet::prelude::*;
use serde::Deserialize;
use serde_json::Value as Json;
use serde_json::json;

/// A Make Your Own playlist, read from `card.toml`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Card {
	pub title: String,
	/// Written by the first push, so every later push updates the same
	/// playlist and a linked card follows it.
	pub card_id: Option<String>,
	pub description: Option<String>,
	/// A cover image url, or a path relative to the card directory.
	pub cover: Option<String>,
	/// The icon of every track naming none, ie `yoto:#<icon id>`.
	pub icon: Option<String>,
	pub tracks: Vec<Track>,
}

/// One track, played as its own chapter so the player's buttons skip
/// between tracks.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Track {
	pub title: String,
	/// A url `yt-dlp` downloads the audio from.
	pub source: Option<String>,
	/// ie `yoto:#<icon id>`.
	pub icon: Option<String>,
}

/// Download the audio of every track with a `source` and no audio yet, ie
/// `<Route path="fetch/*card" {FetchCard}/>`.
#[action(route)]
#[derive(Debug, Default, Component, Reflect)]
#[reflect(Component, Default)]
pub async fn FetchCard(cx: ActionContext<RequestParts>) -> Result<String> {
	let dir = Card::dir(&cx.input)?;
	let card = Card::load(&dir).await?;
	fs_ext::create_dir_all(dir.join(Card::AUDIO_DIR))?;
	let (mut fetched, mut present) = (0, 0);
	for (index, track) in card.tracks.iter().enumerate() {
		let Some(source) = &track.source else {
			continue;
		};
		if Card::find_audio(&dir, index)?.is_some() {
			present += 1;
			continue;
		}
		info!("downloading {}", track.title);
		ChildProcess::new("yt-dlp")
			.with_args(["--quiet", "--no-warnings", "--no-playlist"])
			.with_args([
				"--extract-audio",
				"--format",
				"bestaudio[ext=m4a]/bestaudio",
			])
			.with_args(["--output".into(), Card::audio_template(&dir, index)])
			.with_args([source.as_str()])
			.run_async()
			.await
			.map_err(|err| bevyhow!("downloading {}: {err}", track.title))?;
		fetched += 1;
	}
	format!("downloaded {fetched} tracks, {present} already present").xok()
}

/// Upload every track and the cover, then create or update the playlist, ie
/// `<Route path="push/*card" {PushCard}/>`.
#[action(route)]
#[derive(Debug, Default, Component, Reflect)]
#[reflect(Component, Default)]
pub async fn PushCard(cx: ActionContext<RequestParts>) -> Result<String> {
	let dir = Card::dir(&cx.input)?;
	let card = Card::load(&dir).await?;
	let api = YotoAccount::resolve(&cx.caller).await?.api().await?;

	// every track's audio is found before anything uploads
	let audio = (0..card.tracks.len())
		.map(|index| {
			Card::find_audio(&dir, index)?.ok_or_else(|| {
				bevyhow!(
					"no audio for track {} in {}, run `fetch` first",
					Card::track_key(index),
					dir.join(Card::AUDIO_DIR)
				)
			})
		})
		.collect::<Result<Vec<_>>>()?;
	// icons are resolved before anything uploads too, so a misnamed one
	// costs no upload
	let icons = card.resolve_icons(&api).await?;
	let uploads = card.upload_tracks(&api, &audio).await?;
	let cover_url = match card.cover_source(&dir) {
		Some(cover) => Some(api.upload_cover(&cover).await?),
		None => None,
	};

	let card_id = api
		.put_content(&card.content(&uploads, &icons, cover_url))
		.await?;
	if card.card_id.as_deref() != Some(&card_id) {
		Card::save_card_id(&dir, &card_id).await?;
	}
	format!(
		"pushed `{}` as {card_id}. To link a card, in the Yoto app open the \
		 playlist, choose Link to a card and insert the card in a player.",
		card.title
	)
	.xok()
}

impl Card {
	const FILE: &str = "card.toml";
	const AUDIO_DIR: &str = "audio";
	/// The generic Make Your Own icon.
	const DEFAULT_ICON: &str =
		"yoto:#aUm9i3ex3qqAMYBv-i-O-pYMKuMJGICtR3Vhf289u2Q";
	/// Tracks uploading and transcoding at once.
	const CONCURRENT_UPLOADS: usize = 4;

	/// The `*card` path argument, relative to the workspace root.
	fn dir(parts: &RequestParts) -> Result<AbsPath> {
		let card = parts.captures().joined("card").unwrap_or_default();
		if card.is_empty() {
			return Err(
				HttpError::bad_request("usage: <verb> <card-dir>").into()
			);
		}
		AbsPath::workspace_root().join(card).xok()
	}

	/// Read the `card.toml` in `dir`.
	pub async fn load(dir: &AbsPath) -> Result<Self> {
		let path = dir.join(Self::FILE);
		let bytes = fs_ext::read_async(&path)
			.await
			.map_err(|err| bevyhow!("reading {path}: {err}"))?;
		Self::parse(&bytes).map_err(|err| bevyhow!("{path}: {err}"))
	}

	/// Parse a `card.toml`, refusing unknown fields.
	pub fn parse(bytes: &[u8]) -> Result<Self> {
		MediaType::Toml.deserialize_document::<Self>(bytes)
	}

	fn cover_source(&self, dir: &AbsPath) -> Option<CoverSource> {
		match &self.cover {
			None => None,
			Some(url)
				if url.starts_with("https://")
					|| url.starts_with("http://") =>
			{
				Some(CoverSource::Url(url.clone()))
			}
			Some(path) => Some(CoverSource::File(dir.join(path))),
		}
	}

	/// Each track's icon as named: its own, else the card's, else the
	/// default.
	fn icon_names(&self) -> Vec<&str> {
		self.tracks
			.iter()
			.map(|track| {
				track
					.icon
					.as_deref()
					.or(self.icon.as_deref())
					.unwrap_or(Self::DEFAULT_ICON)
			})
			.collect()
	}

	/// Each track's icon reference, the public icons fetched only where one
	/// is named by title or tag.
	async fn resolve_icons(&self, api: &YotoApi) -> Result<Vec<String>> {
		let names = self.icon_names();
		if names.iter().all(|name| IconIndex::is_id(name)) {
			return names
				.into_iter()
				.map(String::from)
				.collect::<Vec<_>>()
				.xok();
		}
		let index = IconIndex::new(api.public_icons().await?);
		names.into_iter().map(|name| index.resolve(name)).collect()
	}

	/// Upload each track's audio, [`Self::CONCURRENT_UPLOADS`] at a time,
	/// answering in track order.
	async fn upload_tracks(
		&self,
		api: &YotoApi,
		audio: &[AbsPath],
	) -> Result<Vec<TranscodedAudio>> {
		let tracks = self.tracks.iter().zip(audio).collect::<Vec<_>>();
		let mut uploads = Vec::with_capacity(tracks.len());
		for batch in tracks.chunks(Self::CONCURRENT_UPLOADS) {
			uploads.extend(
				async_ext::try_join_all(batch.iter().map(
					|(track, path)| async move {
						let audio = api.upload_audio(path).await?;
						match audio.sent {
							true => info!("uploaded {}", track.title),
							false => info!("{} already uploaded", track.title),
						}
						Ok::<_, BevyError>(audio)
					},
				))
				.await?,
			);
		}
		uploads.xok()
	}

	/// The `POST /content` body, see https://yoto.dev/myo/how-playlists-work
	fn content(
		&self,
		uploads: &[TranscodedAudio],
		icons: &[String],
		cover_url: Option<String>,
	) -> Json {
		let chapters = self
			.tracks
			.iter()
			.zip(uploads)
			.zip(icons)
			.enumerate()
			.map(|(index, ((track, audio), icon))| {
				let key = Self::track_key(index);
				let label = (index + 1).to_string();
				json!({
					"key": key,
					"title": track.title,
					"overlayLabel": label,
					"display": { "icon16x16": icon },
					"tracks": [{
						"key": key,
						"title": track.title,
						"trackUrl": format!("yoto:#{}", audio.sha256),
						"type": "audio",
						"format": audio.format,
						"channels": audio.channels,
						"duration": audio.duration,
						"fileSize": audio.file_size,
						"overlayLabel": label,
						"display": { "icon16x16": icon },
					}],
				})
			})
			.collect::<Vec<_>>();

		let duration: f64 = uploads.iter().map(|audio| audio.duration).sum();
		let file_size: u64 = uploads.iter().map(|audio| audio.file_size).sum();
		let mut body = json!({
			"title": self.title,
			"content": { "chapters": chapters },
			"metadata": {
				"description": self.description.clone().unwrap_or_default(),
				"media": {
					"duration": duration,
					"fileSize": file_size,
					"readableFileSize": (file_size as f64 / 1e5).round() / 10.,
				},
			},
		});
		if let Some(card_id) = &self.card_id {
			body["cardId"] = json!(card_id);
		}
		if let Some(cover_url) = cover_url {
			body["metadata"]["cover"] = json!({ "imageL": cover_url });
		}
		body
	}

	/// The zero padded track number, the chapter key and audio file stem.
	fn track_key(index: usize) -> String { format!("{:02}", index + 1) }

	/// The `yt-dlp` output template for track `index`, ie `audio/01.%(ext)s`.
	fn audio_template(dir: &AbsPath, index: usize) -> SmolStr {
		dir.join(Self::AUDIO_DIR)
			.join(format!("{}.%(ext)s", Self::track_key(index)))
			.to_string()
			.into()
	}

	/// `audio/<track key>.<any extension>`. A `yt-dlp` partial, ie
	/// `01.m4a.part`, has the stem `01.m4a` so never matches.
	fn find_audio(dir: &AbsPath, index: usize) -> Result<Option<AbsPath>> {
		let audio_dir = dir.join(Self::AUDIO_DIR);
		if !fs_ext::exists(&audio_dir)? {
			return Ok(None);
		}
		let key = Self::track_key(index);
		ReadDir::files(&audio_dir)?
			.into_iter()
			.find(|path| {
				path.file_stem().is_some_and(|stem| stem == key.as_str())
			})
			.map(AbsPath::new)
			.transpose()?
			.xok()
	}

	/// Write `card_id` into `card.toml`, keeping its formatting and comments.
	async fn save_card_id(dir: &AbsPath, card_id: &str) -> Result {
		let path = dir.join(Self::FILE);
		let mut doc: toml_edit::DocumentMut =
			fs_ext::read_to_string_async(&path).await?.parse()?;
		doc["card_id"] = toml_edit::value(card_id);
		fs_ext::write_async(&path, doc.to_string()).await?;
		OK
	}
}

#[cfg(test)]
mod test {
	use super::*;

	const CARD: &str = r#"
title = "Sing Along"
icon = "star"
cover = "https://example.com/cover.png"

[[tracks]]
title = "One"
source = "https://example.com/one"

[[tracks]]
title = "Two"
icon = "yoto:#moon"
"#;

	fn card() -> Card { Card::parse(CARD.as_bytes()).unwrap() }

	fn audio(sha256: &str) -> TranscodedAudio {
		TranscodedAudio {
			sha256: sha256.into(),
			duration: 60.,
			file_size: 1_500_000,
			channels: json!("stereo"),
			format: json!("aac"),
			sent: true,
		}
	}

	fn icons() -> Vec<String> { vec!["yoto:#one".into(), "yoto:#two".into()] }

	/// A track's icon is its own, else the card's, else the default.
	#[beet::test]
	fn icon_fallbacks() {
		let mut card = card();
		card.icon_names().xpect_eq(vec!["star", "yoto:#moon"]);
		card.icon = None;
		card.icon_names()[0].xpect_eq(Card::DEFAULT_ICON);
	}

	/// Each track is its own chapter, keyed and labelled by number.
	#[beet::test]
	fn a_chapter_per_track() {
		let body =
			card().content(&[audio("aaa"), audio("bbb")], &icons(), None);
		let chapters = body["content"]["chapters"].as_array().unwrap();
		chapters.len().xpect_eq(2);
		chapters[0]["key"].xpect_eq(json!("01"));
		chapters[1]["overlayLabel"].xpect_eq(json!("2"));
		chapters[0]["display"]["icon16x16"].xpect_eq(json!("yoto:#one"));
		chapters[1]["tracks"][0]["display"]["icon16x16"]
			.xpect_eq(json!("yoto:#two"));
		let track = &chapters[1]["tracks"][0];
		track["trackUrl"].xpect_eq(json!("yoto:#bbb"));
		track["format"].xpect_eq(json!("aac"));
	}

	/// The media totals sum every track, and a new card names no card id.
	#[beet::test]
	fn media_totals() {
		let body =
			card().content(&[audio("aaa"), audio("bbb")], &icons(), None);
		let media = &body["metadata"]["media"];
		media["duration"].xpect_eq(json!(120.));
		media["fileSize"].xpect_eq(json!(3_000_000));
		media["readableFileSize"].xpect_eq(json!(3.));
		body.get("cardId").is_none().xpect_true();
	}

	/// A pushed card updates its playlist and keeps its cover.
	#[beet::test]
	fn updates_by_card_id() {
		let mut card = card();
		card.card_id = Some("abc".into());
		let body =
			card.content(&[], &[], Some("https://example.com/c.png".into()));
		body["cardId"].xpect_eq(json!("abc"));
		body["metadata"]["cover"]["imageL"]
			.xpect_eq(json!("https://example.com/c.png"));
	}

	/// A cover is a url Yoto fetches, else a file beside the card.
	#[beet::test]
	fn cover_url_or_file() {
		let dir = AbsPath::workspace_root();
		let mut card = card();
		matches!(card.cover_source(&dir), Some(CoverSource::Url(_)))
			.xpect_true();
		card.cover = Some("cover.png".into());
		matches!(card.cover_source(&dir), Some(CoverSource::File(path)) if path == dir.join("cover.png"))
			.xpect_true();
	}

	/// A misspelt field is refused rather than ignored.
	#[beet::test]
	fn refuses_unknown_fields() {
		Card::parse(b"title = \"a\"\ntracks = []\ncovr = \"x\"")
			.is_err()
			.xpect_true();
	}
}
