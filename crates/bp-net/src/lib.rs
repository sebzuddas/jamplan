//! Network boundary (A12). Every download goes through [`Net`]; nothing else in the workspace
//! depends on an HTTP client. Setting `BP_OFFLINE` (to anything but `0`/empty) disables it.

pub mod sources;

use std::time::Duration;

/// Generic client name: no user, host or project details leave the machine.
pub const USER_AGENT: &str = concat!("BulletProof/", env!("CARGO_PKG_VERSION"));

#[derive(Debug, thiserror::Error)]
pub enum NetError {
    #[error("offline mode (BP_OFFLINE) is set; network access is disabled")]
    Offline,
    #[error(transparent)]
    Http(#[from] reqwest::Error),
    #[error("unexpected response from {0}: {1}")]
    Format(String, String),
}

/// True when `BP_OFFLINE` is set to a non-empty value other than `0`.
pub fn offline_from_env() -> bool {
    std::env::var("BP_OFFLINE").is_ok_and(|v| !v.is_empty() && v != "0")
}

#[derive(Clone)]
pub struct Net {
    client: reqwest::Client,
    offline: bool,
}

impl Net {
    pub fn new(offline: bool) -> Result<Self, NetError> {
        let client = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(120))
            .build()?;
        Ok(Self { client, offline })
    }

    pub fn from_env() -> Result<Self, NetError> {
        Self::new(offline_from_env())
    }

    pub fn is_offline(&self) -> bool {
        self.offline
    }

    fn check(&self) -> Result<(), NetError> {
        if self.offline { Err(NetError::Offline) } else { Ok(()) }
    }

    /// GET a URL and return its body, failing on non-2xx statuses.
    pub async fn get_bytes(&self, url: &str) -> Result<Vec<u8>, NetError> {
        self.check()?;
        let resp = self.client.get(url).send().await?.error_for_status()?;
        Ok(resp.bytes().await?.to_vec())
    }

    /// GET a URL; `Ok(None)` on 404 (e.g. a DEM tile over open sea).
    pub async fn get_bytes_opt(&self, url: &str) -> Result<Option<Vec<u8>>, NetError> {
        self.check()?;
        let resp = self.client.get(url).send().await?;
        if resp.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }
        Ok(Some(resp.error_for_status()?.bytes().await?.to_vec()))
    }

    pub async fn get_json(&self, url: &str) -> Result<serde_json::Value, NetError> {
        self.check()?;
        Ok(self.client.get(url).send().await?.error_for_status()?.json().await?)
    }

    pub async fn post_json(&self, url: &str, body: &serde_json::Value) -> Result<serde_json::Value, NetError> {
        self.check()?;
        Ok(self.client.post(url).json(body).send().await?.error_for_status()?.json().await?)
    }

    pub async fn post_form_text(&self, url: &str, form: &[(&str, &str)]) -> Result<String, NetError> {
        self.post_form_text_timeout(url, form, Duration::from_secs(120)).await
    }

    /// POST a form with a request timeout of its own (slow APIs such as Overpass).
    pub async fn post_form_text_timeout(&self, url: &str, form: &[(&str, &str)], timeout: Duration) -> Result<String, NetError> {
        self.check()?;
        Ok(self.client.post(url).form(form).timeout(timeout).send().await?.error_for_status()?.text().await?)
    }
}
