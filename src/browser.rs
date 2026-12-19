use anyhow::{anyhow, bail, Context, Result};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::{
    path::Path,
    process::{Child, Command, Stdio},
    time::Duration,
};
use tokio::{net::TcpStream, time::sleep};
use tokio_tungstenite::{
    connect_async,
    tungstenite::Message,
    MaybeTlsStream,
    WebSocketStream,
};

const BASE_URL: &str = "https://disconnection.voe.com.ua";
const WEBDRIVER_URL: &str = "http://127.0.0.1:4444";
const FLOORP_BINARY: &str = "/usr/bin/floorp";

type BidiSocket = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub(crate) struct BrowserSession {
    driver: Option<Child>,
    http: reqwest::Client,
    session_id: String,
    socket: BidiSocket,
    context_id: String,
}

impl BrowserSession {
    pub(crate) async fn start(profile: &Path) -> Result<Self> {
        if !profile.is_dir() {
            bail!("Папка профиля не найдена: {}", profile.display());
        }

        let http = reqwest::Client::new();

        // Используем уже работающий geckodriver, если он есть.
        let existing = http
            .get(format!("{WEBDRIVER_URL}/status"))
            .send()
            .await
            .is_ok();

        let driver = if existing {
            println!("Используется существующий geckodriver.");
            None
        } else {
            println!("Запуск geckodriver...");

            let child = Command::new("geckodriver")
                .args(["--host", "127.0.0.1", "--port", "4444"])
                .stdout(Stdio::inherit())
                .stderr(Stdio::inherit())
                .spawn()
                .context("Не удалось запустить geckodriver")?;

            let mut ready = false;

            for _ in 0..50 {
                if http
                    .get(format!("{WEBDRIVER_URL}/status"))
                    .send()
                    .await
                    .is_ok()
                {
                    ready = true;
                    break;
                }

                sleep(Duration::from_millis(200)).await;
            }

            if !ready {
                bail!("geckodriver не запустился на порту 4444");
            }

            Some(child)
        };

        println!("Создание сессии Floorp...");

        let capabilities = json!({
            "capabilities": {
                "alwaysMatch": {
                    "browserName": "firefox",
                    "webSocketUrl": true,
                    "moz:firefoxOptions": {
                        "binary": FLOORP_BINARY,
                        "args": [
                            "-no-remote",
                            "-profile",
                            profile.to_string_lossy()
                        ]
                    }
                }
            }
        });

        let response = http
            .post(format!("{WEBDRIVER_URL}/session"))
            .json(&capabilities)
            .send()
            .await
            .context("Не удалось создать сессию WebDriver")?;

        let status = response.status();
        let body: Value = response.json().await?;

        if !status.is_success() {
            bail!(
                "Не удалось создать сессию Floorp:\n{}",
                serde_json::to_string_pretty(&body)?
            );
        }

        let value = body
            .get("value")
            .ok_or_else(|| anyhow!("WebDriver не вернул value"))?;

        let session_id = value["sessionId"]
            .as_str()
            .ok_or_else(|| anyhow!("WebDriver не вернул sessionId"))?
            .to_string();

        let websocket_url = value["capabilities"]["webSocketUrl"]
            .as_str()
            .ok_or_else(|| anyhow!("WebDriver не вернул webSocketUrl"))?
            .to_string();

        println!("Подключение к WebDriver BiDi...");

        let (mut socket, _) = connect_async(&websocket_url)
            .await
            .context("Не удалось подключиться к WebDriver BiDi")?;

        let tree = bidi_command(
            &mut socket,
            1,
            "browsingContext.getTree",
            json!({ "maxDepth": 0 }),
        )
        .await?;

        let context_id = tree["contexts"][0]["context"]
            .as_str()
            .ok_or_else(|| anyhow!("Не удалось получить browsing context"))?
            .to_string();

        Ok(Self {
            driver,
            http,
            session_id,
            socket,
            context_id,
        })
    }

    pub(crate) async fn navigate(&self, url: &str) -> Result<()> {
        let response = self
            .http
            .post(format!("{WEBDRIVER_URL}/session/{}/url", self.session_id))
            .json(&json!({ "url": url }))
            .send()
            .await?;

        if !response.status().is_success() {
            bail!("Ошибка навигации: {}", response.text().await?);
        }

        Ok(())
    }

    pub(crate) async fn evaluate(&mut self, expression: &str) -> Result<Value> {
        let result = bidi_command(
            &mut self.socket,
            2,
            "script.evaluate",
            json!({
                "expression": expression,
                "target": { "context": self.context_id },
                "awaitPromise": true,
                "resultOwnership": "none"
            }),
        )
        .await?;

        if result["type"] == "exception" {
            bail!(
                "Ошибка JavaScript:\n{}",
                serde_json::to_string_pretty(&result)?
            );
        }

        let value = result["result"]["value"]
            .as_str()
            .ok_or_else(|| anyhow!("JavaScript не вернул строку: {result}"))?;

        serde_json::from_str(value)
            .context("Не удалось разобрать JSON из браузера")
    }

    pub(crate) async fn close(mut self) {
        let _ = self
            .http
            .delete(format!("{WEBDRIVER_URL}/session/{}", self.session_id))
            .send()
            .await;

        // Не завершаем чужой geckodriver.
        if let Some(mut driver) = self.driver.take() {
            let _ = driver.kill();
            let _ = driver.wait();
        }
    }
}

async fn bidi_command(
    socket: &mut BidiSocket,
    id: u64,
    method: &str,
    params: Value,
) -> Result<Value> {
    socket
        .send(Message::Text(
            json!({
                "id": id,
                "method": method,
                "params": params
            })
            .to_string()
            .into(),
        ))
        .await?;

    loop {
        let message = socket
            .next()
            .await
            .ok_or_else(|| anyhow!("BiDi-соединение закрыто"))??;

        let text = match message {
            Message::Text(text) => text.to_string(),
            Message::Close(_) => bail!("BiDi-соединение закрыто браузером"),
            _ => continue,
        };

        let value: Value = serde_json::from_str(&text)?;

        if value["id"].as_u64() != Some(id) {
            continue;
        }

        if let Some(error) = value.get("error") {
            bail!(
                "BiDi {method}: {}",
                value["message"]
                    .as_str()
                    .unwrap_or_else(|| error.as_str().unwrap_or("неизвестная ошибка"))
            );
        }

        return Ok(value.get("result").cloned().unwrap_or(Value::Null));
    }
}

pub(crate) async fn initialize_page(browser: &mut BrowserSession) -> Result<String> {
    println!("Открытие сайта VOE...");
    browser.navigate(&format!("{BASE_URL}/")).await?;

    println!("Ожидание загрузки сайта и прохождения Cloudflare...");

    let expression = r#"
        JSON.stringify((() => {
            const selectors = [
                'input[name="csrf"]',
                'input[name="csrf_token"]',
                'meta[name="csrf-token"]',
                'meta[name="csrf"]'
            ];

            let csrf = null;

            for (const selector of selectors) {
                const element = document.querySelector(selector);
                if (!element) continue;

                const value = element.value || element.getAttribute("content");

                if (value) {
                    csrf = value;
                    break;
                }
            }

            const text = document.body?.innerText || "";
            const title = document.title || "";

            const cloudflare =
                /checking your browser|verify you are human|just a moment/i.test(title + " " + text) ||
                !!document.querySelector(
                    'iframe[src*="challenges.cloudflare.com"], #challenge-form, .cf-challenge'
                );

            return {
                host: location.hostname,
                ready: document.readyState,
                csrf,
                cloudflare
            };
        })())
    "#;

    let mut last_state = String::new();

    for _ in 0..180 {
        if let Ok(result) = browser.evaluate(expression).await {
            let host = result["host"].as_str().unwrap_or("");
            let ready = result["ready"].as_str().unwrap_or("");
            let csrf = result["csrf"].as_str();
            let cloudflare = result["cloudflare"].as_bool().unwrap_or(false);

            if host == "disconnection.voe.com.ua"
                && matches!(ready, "interactive" | "complete")
                && csrf.is_some_and(|v| !v.is_empty())
                && !cloudflare
            {
                println!("Сайт готов, Cloudflare пройден.");
                return Ok(csrf.unwrap().to_string());
            }

            let state = if cloudflare {
                "Ожидание проверки Cloudflare"
            } else if host != "disconnection.voe.com.ua" {
                "Ожидание перехода на сайт"
            } else if ready != "complete" {
                "Загрузка страницы"
            } else {
                "Ожидание CSRF-токена"
            };

            if state != last_state {
                println!("{state}...");
                last_state = state.to_string();
            }
        }

        sleep(Duration::from_secs(1)).await;
    }

    bail!("Сайт не стал готов за 180 секунд")
}
