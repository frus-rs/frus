//! The server, as functions. Nothing here knows what the answers are for.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use frus::dio::{BaseOptions, CancelToken, Dio, DioException, Options, ProgressCallback};
use messenger_protocol::{
    Join, Media, Message, News, Outgoing, PushAddress, PushKey, Receipts, Session, Typing,
};
use serde::{de::DeserializeOwned, Serialize};

use crate::models::messenger::{Account, Place};

/// Why the server did not do what it was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApiError {
    /// It could not be reached, or not in time: worth trying again.
    Offline,
    /// It does not know this session any more.
    SignedOut,
    /// It says no, and would say it again.
    Refused,
}

impl From<DioException> for ApiError {
    fn from(error: DioException) -> Self {
        match error.response.and_then(|response| response.status_code) {
            Some(401) => ApiError::SignedOut,
            Some(400..500) => ApiError::Refused,
            _ => ApiError::Offline,
        }
    }
}

/// A server, and who is asking.
#[derive(Clone)]
pub struct Api {
    dio: Arc<Dio>,
    base: String,
    token: String,
}

impl Api {
    pub fn new(account: &Account) -> Self {
        Self::at(&account.server, &account.token)
    }

    fn at(base: &str, token: &str) -> Self {
        let dio = Dio::with_options(
            BaseOptions::new()
                .connect_timeout(Duration::from_secs(8))
                // Longer than the server keeps a request for news open.
                .receive_timeout(Duration::from_secs(40)),
        );
        Self {
            dio: Arc::new(dio),
            base: base.to_owned(),
            token: token.to_owned(),
        }
    }

    /// Asks `server` to be known as `name`.
    pub async fn join(server: &str, name: &str) -> Result<Session, ApiError> {
        let join = Join { name: name.into() };
        Self::at(server, "").post("/join", &join).await
    }

    /// Says who asks, and what is sent.
    fn signed(&self, content_type: &str) -> Options {
        let mut options = Options::new().content_type(content_type);
        options.headers = Some(
            [("Authorization", format!("Bearer {}", self.token))]
                .into_iter()
                .collect(),
        );
        options
    }

    async fn post<T: DeserializeOwned + 'static>(
        &self,
        path: &str,
        body: &impl Serialize,
    ) -> Result<T, ApiError> {
        let request = self.dio.post(format!("{}{path}", self.base));
        let request = request
            .options(self.signed("application/json"))
            .data_json(body);
        request.json::<T>().await?.data.ok_or(ApiError::Refused)
    }

    /// Like [`post`](Self::post), for what has no answer.
    async fn tell(&self, path: &str, body: &impl Serialize) -> Result<(), ApiError> {
        let request = self.dio.post(format!("{}{path}", self.base));
        let request = request
            .options(self.signed("application/json"))
            .data_json(body);
        request.text().await?;
        Ok(())
    }

    /// Waits for what happened since `place`. `stop` ends the wait.
    pub async fn news(&self, place: &Place, stop: &CancelToken) -> Result<News, ApiError> {
        let request = self
            .dio
            .get(format!("{}/events", self.base))
            .query("after", place.next.to_string())
            .query("writing", place.writing.to_string())
            .cancel_token(stop);
        let mut options = self.signed("application/json");
        if cfg!(target_arch = "wasm32") {
            // A browser does not say when it is connected: the wait for the first word of the
            // answer counts as connecting, and here it is long on purpose.
            options.connect_timeout = Some(Duration::from_secs(40));
        }
        let request = request.options(options);
        request.json::<News>().await?.data.ok_or(ApiError::Offline)
    }

    pub async fn send(&self, message: &Outgoing) -> Result<Message, ApiError> {
        self.post("/messages", message).await
    }

    pub async fn receipts(&self, receipts: &Receipts) -> Result<(), ApiError> {
        self.tell("/receipts", receipts).await
    }

    pub async fn typing(&self, to: &str) -> Result<(), ApiError> {
        self.tell("/typing", &Typing { to: to.into() }).await
    }

    /// The key an address must be made for, for the server to send to it.
    pub async fn push_key(&self) -> Result<String, ApiError> {
        let request = self.dio.get(format!("{}/push", self.base));
        let answer = request.json::<PushKey>().await?.data;
        Ok(answer.ok_or(ApiError::Refused)?.key)
    }

    /// Where this device is reached while the application is closed, or nowhere any more.
    pub async fn reach(&self, address: Option<String>) -> Result<(), ApiError> {
        self.tell("/push", &PushAddress { address }).await
    }

    /// Sends a file, writing in `progress` how much has gone, in thousandths. Gives its id.
    pub async fn upload(
        &self,
        bytes: Vec<u8>,
        mime: &str,
        progress: Arc<AtomicU32>,
    ) -> Result<String, ApiError> {
        let request = self.dio.post(format!("{}/media", self.base));
        let request = request
            .options(self.signed(mime))
            .data(bytes)
            .on_send_progress(ProgressCallback::new(move |sent, total| {
                if total > 0 {
                    let part = sent.saturating_mul(1000) / total as u64;
                    progress.store(part as u32, Ordering::Relaxed);
                }
            }));
        let media = request.json::<Media>().await?.data;
        Ok(media.ok_or(ApiError::Refused)?.id)
    }

    /// Where a file is read, by whoever knows its name.
    pub fn media_url(server: &str, id: &str) -> String {
        format!("{server}/media/{id}")
    }

    /// Copies a file of the server's into one of the device's.
    pub async fn download(&self, id: &str, to: std::path::PathBuf) -> Result<(), ApiError> {
        let url = Self::media_url(&self.base, id);
        self.dio.get(url).download(to).await?;
        Ok(())
    }
}

/// What a person types as an address, made into one: `192.168.1.20` is
/// `http://192.168.1.20:7878`.
pub fn server_address(typed: &str) -> Option<String> {
    let typed = typed.trim().trim_end_matches('/');
    let (scheme, host) = typed.split_once("://").unwrap_or(("http", typed));
    let known = scheme == "http" || scheme == "https";
    if !known || host.is_empty() || host.contains(|c: char| c.is_whitespace() || c == '/') {
        return None;
    }
    let port = match host.contains(':') || scheme == "https" {
        true => "",
        false => ":7878",
    };
    Some(format!("{scheme}://{host}{port}"))
}
