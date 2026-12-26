//! Вход через ChatGPT и токены для запросов по подписке пользователя.
//! Описание протокола: https://developers.openai.com/siwc/token-sharing-open-source

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use jsonwebtoken::{jwk::JwkSet, Algorithm, DecodingKey, Validation};
use reqwest::{Client, Url};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::db::Database;
use crate::secrets;

pub const PROTOCOL: &str = "chatgpt";
pub const USAGE_URL: &str = "https://chatgpt.com/settings/usage";
/// Временный идентификатор: при первом входе OpenAI выдаёт этой копии Jesse постоянный.
const FIRST_CLIENT: &str = "dynamic_agent_client";
const PLAN_SCOPE: &str = "chatgpt.tokens.use.direct";
const SCOPES: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
const CALLBACK_PATH: &str = "/auth/callback";
const LOGIN_TIMEOUT: Duration = Duration::from_secs(300);
/// Запас, чтобы токен не истёк во время запроса.
const REFRESH_MARGIN: i64 = 300;

const HOST_KEY: &str = "chatgpt_host";
const CLIENT_KEY: &str = "chatgpt_client";
const SESSION_KEY: &str = "chatgpt_session";

#[derive(Clone)]
pub struct Endpoints {
    /// Адрес, который OpenAI указывает как издателя токенов.
    pub issuer: String,
    pub api: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            issuer: "https://auth.openai.com".into(),
            api: "https://api.openai.com/v1".into(),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Session {
    client_id: String,
    subject: String,
    email: Option<String>,
    access_token: String,
    refresh_token: Option<String>,
    expires_at: i64,
    plan: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub signed_in: bool,
    pub email: Option<String>,
    /// Пользователь разрешил тратить подписку на запросы Jesse.
    pub plan: bool,
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    refresh_token: Option<String>,
    id_token: Option<String>,
    expires_in: Option<i64>,
    scope: Option<String>,
}

#[derive(Deserialize)]
struct Claims {
    sub: String,
    email: Option<String>,
    nonce: Option<String>,
}

pub struct Account {
    db: Arc<Database>,
    client: Client,
    pub endpoints: Endpoints,
    /// Токен обновления одноразовый, поэтому сессию меняет только один запрос за раз.
    session: Mutex<()>,
    login: std::sync::Mutex<CancellationToken>,
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// 244 случайных бита.
fn random() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

fn has_plan(scope: &str) -> bool {
    scope.split_whitespace().any(|s| s == PLAN_SCOPE)
}

fn error_code(body: &str) -> String {
    let value: Value = serde_json::from_str(body).unwrap_or_default();
    [&value["error"]["code"], &value["error"], &value["code"]]
        .iter()
        .find_map(|v| v.as_str())
        .unwrap_or_default()
        .to_owned()
}

fn network(error: reqwest::Error) -> String {
    format!("Нет связи с OpenAI: {}", error.without_url())
}

/// Код и пояснение OpenAI. Остальное тело ответа не показываем: в нём могут быть данные входа.
fn error_text(status: reqwest::StatusCode, body: &str) -> String {
    let value: Value = serde_json::from_str(body).unwrap_or_default();
    let reason = [&value["error_description"], &value["error"]["message"]]
        .iter()
        .find_map(|v| v.as_str())
        .map(|text| format!(": {}", text.chars().take(300).collect::<String>()))
        .unwrap_or_default();
    format!("OpenAI ответил {status} {}{reason}", error_code(body))
}

enum TokenError {
    /// OpenAI больше не принимает код или токен, нужен новый вход.
    Expired(String),
    Other(String),
}

impl From<TokenError> for String {
    fn from(error: TokenError) -> Self {
        match error {
            TokenError::Expired(text) | TokenError::Other(text) => text,
        }
    }
}

impl Account {
    pub fn new(db: Arc<Database>, endpoints: Endpoints) -> Self {
        Self {
            db,
            client: Client::builder()
                .connect_timeout(Duration::from_secs(20))
                .build()
                .unwrap_or_default(),
            endpoints,
            session: Mutex::new(()),
            login: std::sync::Mutex::new(CancellationToken::new()),
        }
    }

    fn load(&self) -> Result<Option<Session>, String> {
        let Some(stored) = self.db.get_value(SESSION_KEY)? else {
            return Ok(None);
        };
        let session = secrets::reveal(&stored)
            .and_then(|text| serde_json::from_str(&text).map_err(|e| e.to_string()));
        // Запись другой учётной записи Windows прочитать нельзя. Тогда нужен новый вход.
        Ok(session.ok())
    }

    fn save(&self, session: &Session) -> Result<(), String> {
        let text = serde_json::to_string(session).map_err(|e| e.to_string())?;
        self.db.set_value(SESSION_KEY, &secrets::protect(&text)?)
    }

    pub fn status(&self) -> Result<Status, String> {
        Ok(self.load()?.map_or_else(Status::default, |s| Status {
            signed_in: true,
            email: s.email,
            plan: s.plan,
        }))
    }

    pub fn cancel_login(&self) {
        if let Ok(login) = self.login.lock() {
            login.cancel();
        }
    }

    /// Открывает страницу входа через `open` и ждёт возврата из браузера.
    pub async fn login(
        &self,
        open: impl FnOnce(&str) -> Result<(), String>,
    ) -> Result<Status, String> {
        let cancel = CancellationToken::new();
        {
            let mut login = self.login.lock().map_err(|e| e.to_string())?;
            login.cancel();
            *login = cancel.clone();
        }
        tokio::select! {
            _ = cancel.cancelled() => Err("Вход отменён.".into()),
            _ = tokio::time::sleep(LOGIN_TIMEOUT) => Err("Время входа вышло. Попробуйте снова.".into()),
            result = self.login_in_browser(open) => result,
        }
    }

    async fn login_in_browser(
        &self,
        open: impl FnOnce(&str) -> Result<(), String>,
    ) -> Result<Status, String> {
        let host = match self.db.get_value(HOST_KEY)? {
            Some(host) => host,
            None => {
                let host = format!("urn:uuid:{}", Uuid::new_v4());
                self.db.set_value(HOST_KEY, &host)?;
                host
            }
        };
        let known_client = self.db.get_value(CLIENT_KEY)?;
        let plan_declined = self.load()?.is_some_and(|s| !s.plan);

        let listener = TcpListener::bind(("127.0.0.1", 0))
            .await
            .map_err(|e| format!("Не удалось подготовить вход: {e}"))?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let redirect = format!("http://127.0.0.1:{port}{CALLBACK_PATH}");
        let (state, nonce, verifier) = (random(), random(), random());
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier));

        let mut url = Url::parse(&format!("{}/api/accounts/authorize", self.endpoints.issuer))
            .map_err(|e| e.to_string())?;
        {
            let mut query = url.query_pairs_mut();
            query
                .append_pair("client_id", known_client.as_deref().unwrap_or(FIRST_CLIENT))
                .append_pair("ext_agent_host_id", &host)
                .append_pair("response_type", "code")
                .append_pair("redirect_uri", &redirect)
                .append_pair("scope", SCOPES)
                .append_pair("resource", &self.endpoints.api)
                .append_pair("state", &state)
                .append_pair("nonce", &nonce)
                .append_pair("code_challenge", &challenge)
                .append_pair("code_challenge_method", "S256");
            if known_client.is_none() {
                query.append_pair("agent_name_hint", "Jesse");
            }
            if plan_declined {
                query.append_pair("prompt", "consent");
            }
        }
        open(url.as_str())?;

        let mut answer = wait_for_callback(&listener, &state).await?;
        if let Some(error) = answer.get("error") {
            if error == "access_denied" {
                return Err("Вы не разрешили доступ, поэтому вход не выполнен.".into());
            }
            // Прежняя регистрация могла стать недействительной. Следующая попытка начнёт заново.
            if !matches!(error.as_str(), "server_error" | "temporarily_unavailable") {
                self.db.delete_value(CLIENT_KEY)?;
            }
            return Err(format!("OpenAI отклонил вход: {error}. Попробуйте снова."));
        }
        let client_id = answer
            .remove("client_id")
            .filter(|id| id != FIRST_CLIENT)
            .or(known_client)
            .ok_or("OpenAI не прислал идентификатор приложения. Попробуйте снова.")?;
        let code = answer
            .remove("code")
            .ok_or("OpenAI не прислал код входа. Попробуйте снова.")?;
        // Сохраняем до обмена кода: при отказе повторный вход с этим идентификатором
        // показывает в браузере причину, а новая регистрация снова скрыла бы её.
        self.db.set_value(CLIENT_KEY, &client_id)?;

        let _guard = self.session.lock().await;
        let result = self
            .request_tokens(&[
                ("grant_type", "authorization_code"),
                ("client_id", &client_id),
                ("code", &code),
                ("code_verifier", &verifier),
                ("redirect_uri", &redirect),
                ("resource", &self.endpoints.api),
            ])
            .await;
        let tokens = match result {
            Ok(tokens) => tokens,
            Err(error) => {
                let hint = if matches!(error, TokenError::Expired(_)) {
                    " Нажмите «Продолжить с ChatGPT» ещё раз: OpenAI покажет причину в браузере. Чаще всего так бывает, если у выбранного аккаунта нет платного плана."
                } else {
                    ""
                };
                return Err(format!("Вход не завершён. {}.{hint}", String::from(error)));
            }
        };
        let id_token = tokens
            .id_token
            .as_deref()
            .ok_or("OpenAI не подтвердил личность. Попробуйте снова.")?;
        let claims = self.verify(id_token, &client_id, &nonce).await?;
        let scope = tokens.scope.or_else(|| answer.remove("scope"));
        let session = Session {
            client_id,
            subject: claims.sub,
            email: claims.email,
            access_token: tokens.access_token,
            refresh_token: tokens.refresh_token,
            expires_at: now() + tokens.expires_in.unwrap_or(3600),
            plan: has_plan(scope.as_deref().unwrap_or_default()),
        };
        self.save(&session)?;
        self.status()
    }

    async fn request_tokens(&self, form: &[(&str, &str)]) -> Result<Tokens, TokenError> {
        let other = |e: reqwest::Error| TokenError::Other(network(e));
        let response = self
            .client
            .post(format!(
                "{}/api/accounts/oauth/token",
                self.endpoints.issuer
            ))
            .timeout(Duration::from_secs(30))
            .form(form)
            .send()
            .await
            .map_err(other)?;
        let status = response.status();
        let body = response.text().await.map_err(other)?;
        if !status.is_success() {
            let text = error_text(status, &body);
            return Err(match error_code(&body).as_str() {
                "invalid_grant"
                | "invalid_refresh_token"
                | "token_expired"
                | "refresh_token_expired"
                | "refresh_token_invalidated"
                | "refresh_token_reused" => TokenError::Expired(text),
                _ => TokenError::Other(text),
            });
        }
        serde_json::from_str(&body)
            .map_err(|_| TokenError::Other("Неверный формат ответа OpenAI при входе.".into()))
    }

    async fn configuration(&self) -> Result<Value, String> {
        self.get_json(&format!(
            "{}/.well-known/openid-configuration",
            self.endpoints.issuer
        ))
        .await
    }

    async fn get_json(&self, url: &str) -> Result<Value, String> {
        self.client
            .get(url)
            .timeout(Duration::from_secs(30))
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .map_err(network)?
            .json()
            .await
            .map_err(network)
    }

    async fn verify(&self, token: &str, client_id: &str, nonce: &str) -> Result<Claims, String> {
        let fail = |reason: &str| format!("Не удалось проверить вход OpenAI: {reason}.");
        let header = jsonwebtoken::decode_header(token).map_err(|_| fail("неверный токен"))?;
        // Симметричная подпись позволила бы подделать токен открытым ключом.
        if matches!(
            header.alg,
            Algorithm::HS256 | Algorithm::HS384 | Algorithm::HS512
        ) {
            return Err(fail("недопустимая подпись"));
        }
        let configuration = self.configuration().await?;
        let keys_url = configuration["jwks_uri"]
            .as_str()
            .ok_or_else(|| fail("нет адреса ключей"))?;
        // Незнакомые типы ключей пропускаем, чтобы они не мешали нужному.
        let keys = self.get_json(keys_url).await?;
        let keys = JwkSet {
            keys: keys["keys"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|key| serde_json::from_value(key.clone()).ok())
                .collect(),
        };
        let key = header
            .kid
            .as_deref()
            .and_then(|kid| keys.find(kid))
            .ok_or_else(|| fail("нет подходящего ключа"))?;
        let key = DecodingKey::from_jwk(key).map_err(|_| fail("неверный ключ"))?;
        let mut validation = Validation::new(header.alg);
        validation.set_audience(&[client_id]);
        validation.set_issuer(&[&self.endpoints.issuer]);
        validation.set_required_spec_claims(&["exp", "aud", "iss", "sub"]);
        let claims = jsonwebtoken::decode::<Claims>(token, &key, &validation)
            .map_err(|_| fail("подпись или срок действия не подошли"))?
            .claims;
        if claims.nonce.as_deref() != Some(nonce) {
            return Err(fail("ответ относится к другому входу"));
        }
        Ok(claims)
    }

    /// Возвращает действующий токен. `rejected` — токен, который сервер только что отклонил.
    pub async fn access_token(&self, rejected: Option<&str>) -> Result<String, String> {
        let _guard = self.session.lock().await;
        let mut session = self
            .load()?
            .ok_or("Вы не вошли в ChatGPT. Откройте Настройки → Профили моделей и войдите.")?;
        if !session.plan {
            return Err("Доступ к подписке не разрешён. Войдите в ChatGPT ещё раз и разрешите Jesse использовать подписку.".into());
        }
        let fresh = session.expires_at - now() > REFRESH_MARGIN;
        if fresh && rejected != Some(session.access_token.as_str()) {
            return Ok(session.access_token);
        }
        let result = match &session.refresh_token {
            None => Err(TokenError::Expired("Нет токена обновления".into())),
            Some(refresh_token) => {
                self.request_tokens(&[
                    ("grant_type", "refresh_token"),
                    ("client_id", &session.client_id),
                    ("refresh_token", refresh_token),
                    ("resource", &self.endpoints.api),
                ])
                .await
            }
        };
        let tokens = match result {
            Ok(tokens) => tokens,
            Err(TokenError::Expired(text)) => {
                self.db.delete_value(SESSION_KEY)?;
                return Err(format!("Вход в ChatGPT больше не действует. Откройте Настройки → Профили моделей и войдите снова. {text}"));
            }
            Err(error) => return Err(error.into()),
        };
        session.access_token = tokens.access_token;
        session.expires_at = now() + tokens.expires_in.unwrap_or(3600);
        if tokens.refresh_token.is_some() {
            session.refresh_token = tokens.refresh_token;
        }
        if let Some(scope) = &tokens.scope {
            session.plan = has_plan(scope);
        }
        self.save(&session)?;
        Ok(session.access_token)
    }

    /// Удаляет вход с компьютера. `false` — отозвать его на сервере OpenAI не удалось.
    pub async fn logout(&self) -> Result<bool, String> {
        self.cancel_login();
        let _guard = self.session.lock().await;
        let Some(session) = self.load()? else {
            self.db.delete_value(SESSION_KEY)?;
            return Ok(true);
        };
        let revoked = self.revoke(&session).await.unwrap_or(false);
        self.db.delete_value(SESSION_KEY)?;
        Ok(revoked)
    }

    async fn revoke(&self, session: &Session) -> Result<bool, String> {
        let Some(token) = &session.refresh_token else {
            return Ok(false);
        };
        let configuration = self.configuration().await?;
        let url = configuration["revocation_endpoint"]
            .as_str()
            .ok_or("Нет адреса для выхода")?;
        let response = self
            .client
            .post(url)
            .timeout(Duration::from_secs(15))
            .form(&[
                ("token", token.as_str()),
                ("token_type_hint", "refresh_token"),
                ("client_id", &session.client_id),
            ])
            .send()
            .await
            .map_err(network)?;
        Ok(response.status().is_success())
    }
}

/// Ждёт возврата из браузера с нужным `state`. Посторонние запросы не прерывают вход.
async fn wait_for_callback(
    listener: &TcpListener,
    state: &str,
) -> Result<HashMap<String, String>, String> {
    loop {
        let (mut socket, _) = listener
            .accept()
            .await
            .map_err(|e| format!("Ошибка при входе: {e}"))?;
        let read = tokio::time::timeout(Duration::from_secs(5), read_target(&mut socket)).await;
        let answer = read.ok().flatten().and_then(|target| {
            let url = Url::parse("http://127.0.0.1").ok()?.join(&target).ok()?;
            let query: HashMap<_, _> = url.query_pairs().into_owned().collect();
            let expected = query.get("state").is_some_and(|s| s == state);
            (url.path() == CALLBACK_PATH && expected).then_some(query)
        });
        let (status, text) = match &answer {
            Some(query) if query.contains_key("error") => {
                ("200 OK", "Вход не выполнен. Вернитесь в Jesse.")
            }
            Some(_) => (
                "200 OK",
                "Готово. Вернитесь в Jesse, эту вкладку можно закрыть.",
            ),
            None => ("404 Not Found", "Страница не найдена."),
        };
        let page = format!(
            "<!doctype html><html lang=\"ru\"><meta charset=\"utf-8\"><title>Jesse</title>\
             <body style=\"font:18px system-ui;margin:4rem\">{text}</body></html>"
        );
        let response = format!(
            "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
             Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{page}",
            page.len()
        );
        let _ = tokio::time::timeout(
            Duration::from_secs(5),
            socket.write_all(response.as_bytes()),
        )
        .await;
        let _ = socket.shutdown().await;
        if let Some(query) = answer {
            return Ok(query);
        }
    }
}

/// Читает адрес из первой строки HTTP-запроса.
async fn read_target(socket: &mut TcpStream) -> Option<String> {
    let mut data = Vec::new();
    let mut chunk = [0; 2048];
    while !data.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = socket.read(&mut chunk).await.ok()?;
        if n == 0 || data.len() > 64 * 1024 {
            return None;
        }
        data.extend_from_slice(&chunk[..n]);
    }
    let line = String::from_utf8_lossy(&data);
    let mut parts = line.lines().next()?.split(' ');
    (parts.next()? == "GET").then(|| parts.next().map(str::to_owned))?
}
