mod api;
mod browser;
pub mod models;
pub mod schedule;

use anyhow::Result;
use std::path::Path;

use browser::{initialize_page, BrowserSession};
use models::SearchResponse;

/// Клиент для работы с сайтом VOE.
pub struct Lightoff {
    browser: BrowserSession,
    csrf: String,
}

impl Lightoff {
    /// Создаёт соединение с сайтом и ожидает прохождения Cloudflare.
    ///
    /// После подключения браузер остаётся открытым до вызова `close()`.
    pub async fn connect<P: AsRef<Path>>(profile: P) -> Result<Self> {
        let mut browser = BrowserSession::start(profile.as_ref()).await?;

        let csrf = match initialize_page(&mut browser).await {
            Ok(csrf) => csrf,
            Err(error) => {
                browser.close().await;
                return Err(error);
            }
        };

        Ok(Self { browser, csrf })
    }

    /// Ищет расписание отключений по адресу.
    ///
    /// Соединение и браузер переиспользуются между запросами.
    pub async fn search(
        &mut self,
        city: &str,
        street: &str,
        house: &str,
    ) -> Result<SearchResponse> {
        api::search(
            &mut self.browser,
            &self.csrf,
            city,
            street,
            house,
        )
        .await
    }

    /// Закрывает браузер и WebDriver-сессию.
    pub async fn close(self) {
        self.browser.close().await;
    }
}
