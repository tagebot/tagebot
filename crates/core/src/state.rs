use crate::crypto::decrypt_aes_gcm;
use crate::error::AppResult;
use crate::models::BotRecord;
use crate::telegram::TelegramClient;
use crate::traits::{HttpClient, StorageRepo};
use std::sync::Arc;

#[derive(Clone)]
pub struct AppState {
    pub storage: Arc<dyn StorageRepo>,
    pub http: Arc<dyn HttpClient>,
    pub app_secret: String,
    pub public_url: String,
}

impl AppState {
    pub fn tg_client(&self, bot: &BotRecord) -> AppResult<TelegramClient> {
        let token = decrypt_aes_gcm(&self.app_secret, &bot.token_encrypted)?;
        Ok(TelegramClient::new(self.http.clone(), token))
    }

    pub fn tg_client_with_token(&self, token: String) -> TelegramClient {
        TelegramClient::new(self.http.clone(), token)
    }
}
