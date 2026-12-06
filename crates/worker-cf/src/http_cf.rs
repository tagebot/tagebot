use async_trait::async_trait;
use send_wrapper::SendWrapper;
use serde_json::Value;
use teleops_core::error::{AppError, AppResult};
use teleops_core::traits::HttpClient;
use worker::{Fetch, Headers, Method, Request, RequestInit};

pub struct CfHttpClient;

impl CfHttpClient {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl HttpClient for CfHttpClient {
    async fn post_json(&self, url: &str, body: &Value) -> AppResult<Value> {
        let url_owned = url.to_string();
        let body_str = serde_json::to_string(body)
            .map_err(|e| AppError::Telegram(format!("JSON encode failed: {e}")))?;

        SendWrapper::new(async move {
            let mut headers = Headers::new();
            headers
                .set("Content-Type", "application/json")
                .map_err(|e| AppError::Telegram(e.to_string()))?;

            let mut init = RequestInit::new();
            init.with_method(Method::Post)
                .with_headers(headers)
                .with_body(Some(wasm_bindgen::JsValue::from_str(&body_str)));

            let req = Request::new_with_init(&url_owned, &init)
                .map_err(|e| AppError::Telegram(e.to_string()))?;
            let mut resp = Fetch::Request(req)
                .send()
                .await
                .map_err(|e| AppError::Telegram(e.to_string()))?;
            let text = resp
                .text()
                .await
                .map_err(|e| AppError::Telegram(e.to_string()))?;
            serde_json::from_str(&text)
                .map_err(|e| AppError::Telegram(format!("JSON decode failed: {e}")))
        })
        .await
    }

    async fn get_json(&self, url: &str) -> AppResult<Value> {
        let url_owned = url.to_string();
        SendWrapper::new(async move {
            let mut resp = Fetch::Url(
                url_owned
                    .parse()
                    .map_err(|e| AppError::Telegram(format!("Invalid URL: {e}")))?,
            )
            .send()
            .await
            .map_err(|e| AppError::Telegram(e.to_string()))?;
            let text = resp
                .text()
                .await
                .map_err(|e| AppError::Telegram(e.to_string()))?;
            serde_json::from_str(&text)
                .map_err(|e| AppError::Telegram(format!("JSON decode failed: {e}")))
        })
        .await
    }
}
