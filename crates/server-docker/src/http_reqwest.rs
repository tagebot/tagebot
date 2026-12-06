use async_trait::async_trait;
use serde_json::Value;
use std::time::Duration;
use teleops_core::error::{AppError, AppResult};
use teleops_core::traits::HttpClient;

pub struct ReqwestHttpClient {
    client: reqwest::Client,
}

impl ReqwestHttpClient {
    pub fn new() -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(35))
            .build()
            .expect("failed to build reqwest client");
        Self { client }
    }
}

#[async_trait]
impl HttpClient for ReqwestHttpClient {
    async fn post_json(&self, url: &str, body: &Value) -> AppResult<Value> {
        let resp = self
            .client
            .post(url)
            .json(body)
            .send()
            .await
            // Telegram embeds the bot token in the request URL. reqwest errors
            // can include that URL, so never propagate it to logs or clients.
            .map_err(|e| AppError::Telegram(format!("HTTP POST failed: {}", e.without_url())))?;
        resp.json::<Value>()
            .await
            .map_err(|e| AppError::Telegram(format!("JSON decode failed: {}", e.without_url())))
    }

    async fn get_json(&self, url: &str) -> AppResult<Value> {
        let resp = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|e| AppError::Telegram(format!("HTTP GET failed: {}", e.without_url())))?;
        resp.json::<Value>()
            .await
            .map_err(|e| AppError::Telegram(format!("JSON decode failed: {}", e.without_url())))
    }
}
