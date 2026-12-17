//! The Yoto Make Your Own endpoints, see https://yoto.dev/myo/uploading-to-cards
use beet::prelude::*;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value as Json;
use sha2::Sha256;

/// A Yoto api client holding a fresh access token, from
/// [`YotoAccount::api`](crate::prelude::YotoAccount::api).
pub struct YotoApi {
	access_token: String,
}

/// Audio Yoto has transcoded, ready for a track to reference.
#[derive(Debug, Clone)]
pub struct TranscodedAudio {
	/// Referenced by a track as `yoto:#<sha256>`.
	pub sha256: String,
	/// Duration in seconds.
	pub duration: f64,
	/// Size in bytes.
	pub file_size: u64,
	/// ie `stereo`.
	pub channels: Json,
	/// ie `aac`.
	pub format: Json,
	/// Whether the upload sent the bytes, false where Yoto already held them.
	pub sent: bool,
}

/// A public icon, referenced by a chapter as `yoto:#<media_id>`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicIcon {
	pub media_id: String,
	#[serde(default)]
	pub title: Option<String>,
	#[serde(default)]
	pub public_tags: Vec<String>,
}

/// Where a cover image comes from.
#[derive(Debug, Clone)]
pub enum CoverSource {
	/// A url Yoto fetches itself.
	Url(String),
	/// A local image, uploaded.
	File(AbsPath),
}

impl YotoApi {
	const URL: &str = "https://api.yotoplay.com";
	const TRANSCODE_POLL: Duration = Duration::from_secs(1);
	const TRANSCODE_ATTEMPTS: u32 = 300;

	pub fn new(access_token: String) -> Self { Self { access_token } }

	/// Upload an audio file and wait for Yoto to transcode it. Yoto keys
	/// uploads by the file's sha256, so bytes it already holds are not sent
	/// again.
	pub async fn upload_audio(
		&self,
		path: &AbsPath,
	) -> Result<TranscodedAudio> {
		#[derive(Deserialize)]
		struct UploadAnswer {
			upload: Upload,
		}
		#[derive(Deserialize)]
		#[serde(rename_all = "camelCase")]
		struct Upload {
			/// `None` when Yoto already holds the file.
			upload_url: Option<String>,
			upload_id: String,
		}
		let sha256 = digest_ext::hex_file::<Sha256>(path)?;
		let filename = path.file_name().unwrap_or_default();
		let UploadAnswer { upload } = self
			.call(
				self.get("/media/transcode/audio/uploadUrl")
					.with_param("sha256", &sha256)
					.with_param("filename", filename),
			)
			.await?;
		let sent = upload.upload_url.is_some();
		if let Some(upload_url) = upload.upload_url {
			// a presigned url, so no bearer token
			Request::put(upload_url)
				.with_content_type(MediaType::from_path(path))
				.with_body(fs_ext::read_async(path).await?)
				.send()
				.await?
				.into_result()
				.await?;
		}
		TranscodedAudio {
			sent,
			..self.await_transcode(&upload.upload_id).await?
		}
		.xok()
	}

	/// Every public icon Yoto offers.
	pub async fn public_icons(&self) -> Result<Vec<PublicIcon>> {
		#[derive(Deserialize)]
		#[serde(rename_all = "camelCase")]
		struct IconsAnswer {
			display_icons: Vec<PublicIcon>,
		}
		let IconsAnswer { display_icons } =
			self.call(self.get("/media/displayIcons/user/yoto")).await?;
		display_icons.xok()
	}

	/// Set a cover image, answering the url `metadata.cover.imageL` takes.
	pub async fn upload_cover(&self, cover: &CoverSource) -> Result<String> {
		let request = self
			.post("/media/coverImage/user/me/upload")
			.with_param("autoconvert", "true")
			.with_param("coverType", "default");
		let request = match cover {
			CoverSource::Url(url) => request.with_param("imageUrl", url),
			CoverSource::File(path) => request
				.with_content_type(MediaType::from_path(path))
				.with_body(fs_ext::read_async(path).await?),
		};
		let answer: Json = self.call(request).await?;
		answer["coverImage"]["mediaUrl"]
			.as_str()
			.map(str::to_owned)
			.ok_or_else(|| bevyhow!("unexpected cover answer: {answer}"))
	}

	/// Create a playlist, or update the one the body's `cardId` names,
	/// answering its card id.
	pub async fn put_content(&self, body: &Json) -> Result<String> {
		let answer: Json = self
			.call(self.post("/content").with_json_body(body)?)
			.await?;
		answer["card"]["cardId"]
			.as_str()
			.or(answer["cardId"].as_str())
			.map(str::to_owned)
			.ok_or_else(|| {
				bevyhow!("no cardId in the content answer: {answer}")
			})
	}

	async fn await_transcode(
		&self,
		upload_id: &str,
	) -> Result<TranscodedAudio> {
		for _ in 0..Self::TRANSCODE_ATTEMPTS {
			let answer: Json = self
				.call(
					self.get(&format!("/media/upload/{upload_id}/transcoded"))
						.with_param("loudnorm", "false"),
				)
				.await?;
			let transcode = &answer["transcode"];
			if let Some(sha256) = transcode["transcodedSha256"].as_str() {
				let info = &transcode["transcodedInfo"];
				return TranscodedAudio {
					sha256: sha256.to_owned(),
					duration: info["duration"].as_f64().unwrap_or_default(),
					file_size: info["fileSize"].as_u64().unwrap_or_default(),
					channels: info["channels"].clone(),
					format: info["format"].clone(),
					sent: false,
				}
				.xok();
			}
			time_ext::sleep(Self::TRANSCODE_POLL).await;
		}
		bevybail!("timed out waiting for upload {upload_id} to transcode")
	}

	fn get(&self, path: &str) -> Request {
		Request::get(format!("{}{path}", Self::URL))
			.with_auth_bearer(&self.access_token)
	}

	fn post(&self, path: &str) -> Request {
		Request::post(format!("{}{path}", Self::URL))
			.with_auth_bearer(&self.access_token)
	}

	/// Send `request`, a non 2xx answer an error carrying its body.
	async fn call<T: DeserializeOwned>(&self, request: Request) -> Result<T> {
		request.send().await?.into_result().await?.json::<T>().await
	}
}
