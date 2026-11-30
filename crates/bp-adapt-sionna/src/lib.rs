//! Client for the Sionna RT engine service (contract v1). Loopback only: this adapter never
//! reaches the internet, so it works offline and is not part of bp-net's network boundary.

use serde::{Deserialize, Serialize};
use std::time::Duration;

pub const CONTRACT: u32 = 1;
pub const DEFAULT_URL: &str = "http://127.0.0.1:8601";

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("Sionna RT engine is not running at {0} (start it with `just engines-up`)")]
    Unavailable(String),
    #[error("engine URL must be on loopback (127.0.0.1 or localhost), not {0}")]
    NotLoopback(String),
    #[error("engine speaks contract {0}, this app speaks {CONTRACT}")]
    Contract(u32),
    #[error("engine error: {0}")]
    Engine(String),
    #[error(transparent)]
    Http(#[from] reqwest::Error),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Health {
    pub engine: String,
    pub contract: u32,
    pub sionna_rt: String,
    pub mitsuba: String,
    pub drjit: String,
    pub variant: String,
    pub backend: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Tx {
    pub name: String,
    pub position: [f64; 3],
    pub yaw_deg: f64,
    pub power_dbm: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Solver {
    pub max_depth: u32,
    pub samples_per_tx: u64,
    pub seed: u64,
    pub diffraction: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct RadioMapRequest {
    /// Scene XML, relative to the shared scenes directory.
    pub scene: String,
    pub frequency_hz: f64,
    pub pattern: String,
    pub transmitters: Vec<Tx>,
    pub measurement_mesh: Option<String>,
    pub solver: Solver,
}

#[derive(Debug, Clone, Deserialize)]
pub struct RadioMapResponse {
    pub contract: u32,
    pub shape: Vec<usize>,
    /// Base64 little-endian f32, path gain in dB, row-major over `shape` ([tx, cells...]).
    pub path_gain_db: String,
    pub engine: serde_json::Value,
    pub solver: serde_json::Value,
    pub ignored_solver_options: Vec<String>,
    pub timing_s: serde_json::Value,
}

impl RadioMapResponse {
    /// Path gains [dB] as f32, row-major over `shape`.
    pub fn gains(&self) -> Result<Vec<f32>, EngineError> {
        let bytes = b64_decode(&self.path_gain_db).ok_or_else(|| EngineError::Engine("bad base64 in path_gain_db".into()))?;
        if bytes.len() % 4 != 0 {
            return Err(EngineError::Engine("path gain bytes not a multiple of 4".into()));
        }
        Ok(bytes.as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect())
    }
}

#[derive(Clone)]
pub struct Sionna {
    base: String,
    client: reqwest::Client,
}

impl Sionna {
    /// Client for `BP_SIONNA_URL` or the default loopback address.
    pub fn from_env() -> Result<Self, EngineError> {
        let base = std::env::var("BP_SIONNA_URL").unwrap_or_else(|_| DEFAULT_URL.into());
        let host = base.split("://").nth(1).unwrap_or("").split([':', '/']).next().unwrap_or("");
        if !matches!(host, "127.0.0.1" | "localhost" | "[::1]") {
            return Err(EngineError::NotLoopback(base));
        }
        // Radio maps on CPU can take minutes.
        let client = reqwest::Client::builder().no_proxy().timeout(Duration::from_secs(1800)).build()?;
        Ok(Self { base, client })
    }

    pub async fn health(&self) -> Result<Health, EngineError> {
        let h: Health = self
            .client
            .get(format!("{}/health", self.base))
            .timeout(Duration::from_secs(3))
            .send()
            .await
            .map_err(|_| EngineError::Unavailable(self.base.clone()))?
            .error_for_status()?
            .json()
            .await?;
        if h.contract != CONTRACT {
            return Err(EngineError::Contract(h.contract));
        }
        Ok(h)
    }

    pub async fn radio_map(&self, req: &RadioMapRequest) -> Result<RadioMapResponse, EngineError> {
        let resp = self
            .client
            .post(format!("{}/radiomap", self.base))
            .json(req)
            .send()
            .await
            .map_err(|e| if e.is_connect() { EngineError::Unavailable(self.base.clone()) } else { EngineError::Http(e) })?;
        if !resp.status().is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(EngineError::Engine(body));
        }
        let r: RadioMapResponse = resp.json().await?;
        if r.contract != CONTRACT {
            return Err(EngineError::Contract(r.contract));
        }
        Ok(r)
    }
}

/// Minimal standard base64 decoder (no dependency for one call site).
fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let val = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    };
    let s = s.trim_end_matches('=').as_bytes();
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    for chunk in s.chunks(4) {
        let mut acc = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            acc |= val(c)? << (18 - 6 * i);
        }
        let n = chunk.len();
        out.push((acc >> 16) as u8);
        if n > 2 { out.push((acc >> 8) as u8); }
        if n > 3 { out.push(acc as u8); }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_round_trip_of_f32() {
        // "AACAPwAAAEA=" is [1.0f32, 2.0f32] little-endian.
        let b = super::b64_decode("AACAPwAAAEA=").unwrap();
        let v: Vec<f32> = b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        assert_eq!(v, [1.0, 2.0]);
    }
}
