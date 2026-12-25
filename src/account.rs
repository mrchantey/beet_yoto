//! The Yoto sign in: authorization code with PKCE through a loopback
//! redirect, the session kept in this user's [`UserSecretStore`] and
//! refreshed as it lapses.
use crate::prelude::*;
use beet::prelude::*;
use serde::Deserialize;

/// `<YotoAccount client_id="..">`: the Yoto developer client the routes
/// beneath it sign in with, a public client registered with the redirect
/// `http://127.0.0.1:8787/oauth/callback`.
#[derive(Debug, Default, Clone, Component, Reflect)]
#[reflect(Component, Default)]
pub struct YotoAccount {
	/// The client id from the Yoto developer dashboard, public by design.
	pub client_id: String,
}

/// Sign in through the browser, keeping the session for every later verb,
/// ie `<Route path="login" {YotoLogin}/>`.
#[action(exchange)]
#[derive(Debug, Default, Component, Reflect)]
#[reflect(Component, Default)]
pub async fn YotoLogin(cx: ActionContext<Request>) -> Result<String> {
	let account = YotoAccount::resolve(&cx.caller).await?;
	account.login(cx.caller.world()).await?;
	format!(
		"signed in to yoto, the session kept in {}",
		YotoAccount::store().describe()
	)
	.xok()
}

impl YotoAccount {
	const AUTHORIZE_URL: &str = "https://login.yotoplay.com/authorize";
	const TOKEN_URL: &str = "https://login.yotoplay.com/oauth/token";
	const AUDIENCE: &str = "https://api.yotoplay.com";
	/// Manage Make Your Own content, and refresh without a person present.
	const SCOPES: &str = "user:content:manage offline_access";
	/// Fixed rather than ephemeral: the provider accepts only the exact
	/// redirect registered with the client.
	const REDIRECT_PORT: u16 = 8787;
	/// The user secret holding the session, rotated on every refresh.
	const SESSION: &str = "YOTO_OAUTH";

	/// The account declared above `caller`.
	pub async fn resolve(caller: &AsyncEntity) -> Result<Self> {
		caller.get_in_ancestors_cloned::<Self>().await.map_err(|_| {
			bevyhow!(
				"no `<YotoAccount client_id=..>` declared above this route"
			)
		})
	}

	/// An api client holding a fresh access token.
	pub async fn api(&self) -> Result<YotoApi> {
		YotoApi::new(self.access_token().await?).xok()
	}

	/// Sign in through the browser, keeping the session.
	pub async fn login(&self, world: &AsyncWorld) -> Result<OAuthTokens> {
		let pkce = Pkce::new()?;
		let state = OAuthState::new()?;
		let receiver =
			LoopbackRedirect::open_at(world, Self::REDIRECT_PORT).await?;
		let redirect_uri = receiver.redirect_uri();
		let query = params([
			("audience", Self::AUDIENCE),
			("scope", Self::SCOPES),
			("response_type", "code"),
			("client_id", &self.client_id),
			("code_challenge", pkce.challenge()),
			("code_challenge_method", Pkce::METHOD),
			("redirect_uri", &redirect_uri),
			("state", state.as_str()),
		]);
		OAuthBrowser::open(
			"a Yoto sign in",
			&format!("{}?{query}", Self::AUTHORIZE_URL),
		)
		.await?;
		let code = receiver.wait(&state).await?.code;

		let now = Timestamp::now();
		let tokens = self
			.request_tokens(&[
				("grant_type", "authorization_code"),
				("code_verifier", pkce.verifier()),
				("code", &code),
				("redirect_uri", &redirect_uri),
			])
			.await?
			.signed_in(now)?;
		Self::save(&tokens).await?;
		tokens.xok()
	}

	/// The kept access token, refreshed first where it is about to lapse.
	async fn access_token(&self) -> Result<String> {
		let tokens = Self::load().await?;
		if tokens.is_fresh(Timestamp::now()) {
			return tokens.access_token().to_string().xok();
		}
		// refresh tokens are single use, so one process redeems it at a time,
		// reading the session again under the lock in case another just did
		let session = SecretRef::new(Self::SESSION);
		let _lock = Self::store().lock(&session).await?;
		let tokens = Self::load().await?;
		let now = Timestamp::now();
		if tokens.is_fresh(now) {
			return tokens.access_token().to_string().xok();
		}
		let refresh_token = tokens.refresh_token().ok_or_else(|| {
			bevyhow!("the yoto session has no refresh token, run `login`")
		})?;
		let tokens = self
			.request_tokens(&[
				("grant_type", "refresh_token"),
				("refresh_token", refresh_token),
			])
			.await
			.map_err(|err| {
				bevyhow!("refreshing the yoto session, run `login`: {err}")
			})?
			.refreshed(&tokens, now);
		Self::save(&tokens).await?;
		tokens.access_token().to_string().xok()
	}

	/// A token endpoint request as this client.
	async fn request_tokens(
		&self,
		form: &[(&str, &str)],
	) -> Result<TokenAnswer> {
		let form = params(
			[("client_id", self.client_id.as_str())]
				.into_iter()
				.chain(form.iter().copied()),
		);
		Request::post(Self::TOKEN_URL)
			.with_content_type(MediaType::FormUrlEncoded)
			.with_body(form)
			.send()
			.await?
			.into_result()
			.await?
			.json::<TokenAnswer>()
			.await
	}

	/// This user's secret store, shared by every checkout on the machine.
	fn store() -> SecretStore { SecretStore::new(UserSecretStore::default()) }

	async fn load() -> Result<OAuthTokens> {
		let session = Self::store()
			.require(&SecretRef::new(Self::SESSION), || {
				"sign in with `just cli login`".into()
			})
			.await?;
		serde_json::from_str::<OAuthTokens>(session.expose())?.xok()
	}

	async fn save(tokens: &OAuthTokens) -> Result {
		Self::store()
			.overwrite(
				&SecretRef::new(Self::SESSION),
				&serde_json::to_string(tokens)?,
				Some("yoto OAuth session, rotated on refresh"),
				Some(SecretRoll::manual("just cli login")),
			)
			.await
	}
}

/// A token endpoint answer.
#[derive(Deserialize)]
struct TokenAnswer {
	access_token: String,
	refresh_token: Option<SmolStr>,
	/// Seconds until the access token lapses.
	expires_in: u64,
}

impl TokenAnswer {
	fn signed_in(self, now: Timestamp) -> Result<OAuthTokens> {
		if self.refresh_token.is_none() {
			bevybail!(
				"the sign in returned no refresh token, is `offline_access` granted?"
			);
		}
		OAuthTokens::signed_in(
			self.access_token,
			self.refresh_token,
			Duration::from_secs(self.expires_in),
			now,
		)
		.xok()
	}

	fn refreshed(self, held: &OAuthTokens, now: Timestamp) -> OAuthTokens {
		held.refreshed(
			self.access_token,
			self.refresh_token,
			Duration::from_secs(self.expires_in),
			now,
		)
	}
}

/// `key=value` pairs as an encoded query string.
fn params<'a>(pairs: impl IntoIterator<Item = (&'a str, &'a str)>) -> String {
	let mut params = RequestParams::new();
	for (key, value) in pairs {
		params.push_text(key, value);
	}
	params.to_query()
}
