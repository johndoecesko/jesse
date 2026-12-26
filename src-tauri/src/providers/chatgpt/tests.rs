//! Вход и запросы проверяются на локальной замене серверов OpenAI.

use super::*;
use crate::chatgpt::{Endpoints, Status};
use crate::db::Database;
use crate::images::Image;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use ring::signature::{EcdsaKeyPair, KeyPair, ECDSA_P256_SHA256_FIXED_SIGNING};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::Mutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[derive(Default)]
struct Script {
    /// Запросы: метод и путь, заголовок Authorization, тело.
    log: Vec<(String, String, String)>,
    nonce: String,
    challenge: String,
    audience: Option<String>,
    scope: String,
    expires_in: i64,
    exchange_error: bool,
    refresh_error: Option<&'static str>,
    reject_token: Option<String>,
    stream: String,
    issued: u32,
}

struct Server {
    url: String,
    script: Arc<Mutex<Script>>,
    dir: tempfile::TempDir,
}

const SCOPE: &str = "openid chatgpt.tokens.use.direct";

fn form(body: &str) -> HashMap<String, String> {
    reqwest::Url::parse(&format!("http://x/?{body}"))
        .unwrap()
        .query_pairs()
        .into_owned()
        .collect()
}

impl Server {
    async fn start() -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let script = Arc::new(Mutex::new(Script {
            scope: SCOPE.into(),
            expires_in: 3600,
            ..Default::default()
        }));
        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &rng).unwrap();
        let pair = EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, pkcs8.as_ref(), &rng)
            .unwrap();
        let point = pair.public_key().as_ref().to_vec();
        let (shared, base) = (script.clone(), url.clone());
        tokio::spawn(async move {
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                let mut data = Vec::new();
                let mut chunk = [0; 4096];
                let (head, body) = loop {
                    let n = socket.read(&mut chunk).await.unwrap();
                    data.extend_from_slice(&chunk[..n]);
                    let text = String::from_utf8_lossy(&data).to_string();
                    if let Some((head, body)) = text.split_once("\r\n\r\n") {
                        let length = head
                            .lines()
                            .find_map(|l| {
                                l.to_lowercase()
                                    .strip_prefix("content-length: ")
                                    .map(|v| v.parse::<usize>().unwrap())
                            })
                            .unwrap_or(0);
                        if body.len() >= length {
                            break (head.to_owned(), body.to_owned());
                        }
                    }
                };
                let line = head.lines().next().unwrap().replace(" HTTP/1.1", "");
                let token = head
                    .lines()
                    .find_map(|l| l.strip_prefix("authorization: Bearer "))
                    .unwrap_or_default()
                    .to_owned();
                let (status, answer) = {
                    let mut s = shared.lock().unwrap();
                    s.log.push((line.clone(), token.clone(), body.clone()));
                    match line.as_str() {
                        "GET /.well-known/openid-configuration" => (
                            200,
                            json!({
                                "jwks_uri": format!("{base}/jwks"),
                                "revocation_endpoint": format!("{base}/revoke")
                            })
                            .to_string(),
                        ),
                        "GET /jwks" => (
                            200,
                            json!({ "keys": [
                                { "kty": "новый тип", "kid": "x" },
                                { "kty": "EC", "crv": "P-256", "alg": "ES256", "kid": "k",
                                  "x": URL_SAFE_NO_PAD.encode(&point[1..33]),
                                  "y": URL_SAFE_NO_PAD.encode(&point[33..65]) }
                            ]})
                            .to_string(),
                        ),
                        "POST /revoke" => (200, String::new()),
                        "POST /api/accounts/oauth/token" => {
                            let form = form(&body);
                            if form["grant_type"] == "authorization_code" && s.exchange_error {
                                (400, json!({ "error": "invalid_grant", "error_description": "нет плана" }).to_string())
                            } else if form["grant_type"] == "refresh_token" && s.refresh_error.is_some() {
                                (400, json!({ "error": s.refresh_error }).to_string())
                            } else {
                                if let Some(verifier) = form.get("code_verifier") {
                                    let hash = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier));
                                    assert_eq!(hash, s.challenge);
                                }
                                s.issued += 1;
                                let mut header =
                                    jsonwebtoken::Header::new(jsonwebtoken::Algorithm::ES256);
                                header.kid = Some("k".into());
                                let id_token = jsonwebtoken::encode(&header, &json!({
                                    "iss": base, "sub": "user", "email": "a@example.com", "nonce": s.nonce,
                                    "aud": s.audience.clone().unwrap_or(form["client_id"].clone()),
                                    "exp": chrono::Utc::now().timestamp() + 600
                                }), &jsonwebtoken::EncodingKey::from_ec_der(pkcs8.as_ref())).unwrap();
                                (200, json!({
                                    "access_token": format!("access-{}", s.issued),
                                    "refresh_token": format!("refresh-{}", s.issued),
                                    "id_token": id_token, "expires_in": s.expires_in, "scope": s.scope
                                }).to_string())
                            }
                        }
                        _ if s.reject_token.as_ref() == Some(&token) => (401, "{}".into()),
                        "GET /v1/models" => (
                            200,
                            json!({ "models": [
                                { "slug": "gpt-a", "visibility": "list" },
                                { "slug": "gpt-hidden", "visibility": "hide" }
                            ]})
                            .to_string(),
                        ),
                        "POST /v1/responses" => (200, s.stream.clone()),
                        other => panic!("неожиданный запрос {other}"),
                    }
                };
                let answer = format!(
                    "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                    answer.len()
                );
                socket.write_all(answer.as_bytes()).await.unwrap();
            }
        });
        Self {
            url,
            script,
            dir: tempfile::tempdir().unwrap(),
        }
    }

    fn account(&self) -> Arc<Account> {
        let db = Arc::new(Database::open(&self.dir.path().join("jesse.db")).unwrap());
        Arc::new(Account::new(
            db,
            Endpoints {
                issuer: self.url.clone(),
                api: format!("{}/v1", self.url),
            },
        ))
    }

    /// Входит, заменяя браузер. Возвращает параметры страницы входа.
    async fn login(
        &self,
        account: &Account,
        answer: &str,
    ) -> (HashMap<String, String>, Result<Status, String>) {
        let mut seen = HashMap::new();
        let result = account
            .login(|url| {
                let query: HashMap<String, String> = reqwest::Url::parse(url)
                    .unwrap()
                    .query_pairs()
                    .into_owned()
                    .collect();
                let mut s = self.script.lock().unwrap();
                s.nonce.clone_from(&query["nonce"]);
                s.challenge.clone_from(&query["code_challenge"]);
                let target = query["redirect_uri"].clone();
                let good = format!("{target}?state={}&{answer}", query["state"]);
                tokio::spawn(async move {
                    // Чужой запрос с неверным state не должен прервать вход.
                    let bad = reqwest::get(format!("{target}?state=чужой&code=x")).await;
                    assert_eq!(bad.unwrap().status(), 404);
                    reqwest::get(good).await.unwrap();
                });
                seen = query;
                Ok(())
            })
            .await;
        (seen, result)
    }

    fn requests(&self, path: &str) -> Vec<(String, String)> {
        let s = self.script.lock().unwrap();
        s.log
            .iter()
            .filter(|(line, ..)| line == path)
            .map(|(_, token, body)| (token.clone(), body.clone()))
            .collect()
    }
}

const OK: &str = "code=c&client_id=issued";

#[tokio::test]
async fn first_login_registers_and_later_reuses_the_client() {
    let server = Server::start().await;
    let account = server.account();
    let (first, status) = server.login(&account, OK).await;
    let status = status.unwrap();
    assert!(status.signed_in && status.plan);
    assert_eq!(status.email.as_deref(), Some("a@example.com"));
    assert_eq!(first["client_id"], "dynamic_agent_client");
    assert_eq!(first["agent_name_hint"], "Jesse");
    assert!(first["redirect_uri"].starts_with("http://127.0.0.1:"));

    // Вход сохраняется после перезапуска, но не лежит в базе открытым текстом.
    drop(account);
    let raw = std::fs::read(server.dir.path().join("jesse.db")).unwrap();
    assert!(!String::from_utf8_lossy(&raw).contains("refresh-1"));
    let account = server.account();
    assert_eq!(account.access_token(None).await.unwrap(), "access-1");

    assert!(account.logout().await.unwrap());
    assert_eq!(
        form(&server.requests("POST /revoke")[0].1)["token"],
        "refresh-1"
    );
    assert_eq!(account.status().unwrap(), Status::default());
    let (second, status) = server.login(&account, "code=c").await;
    status.unwrap();
    assert_eq!(second["client_id"], "issued");
    assert_eq!(second["ext_agent_host_id"], first["ext_agent_host_id"]);
    assert!(!second.contains_key("agent_name_hint"));
}

#[tokio::test]
async fn keeps_the_registration_when_the_exchange_fails() {
    let server = Server::start().await;
    let account = server.account();
    server.script.lock().unwrap().exchange_error = true;
    let error = server.login(&account, OK).await.1.unwrap_err();
    assert!(error.contains("invalid_grant: нет плана"), "{error}");
    assert!(!account.status().unwrap().signed_in);
    server.script.lock().unwrap().exchange_error = false;
    let (again, status) = server.login(&account, "code=c").await;
    assert_eq!(again["client_id"], "issued");
    assert!(!again.contains_key("agent_name_hint"));
    assert!(status.unwrap().plan);
}

#[tokio::test]
async fn rejects_denied_and_foreign_logins() {
    let server = Server::start().await;
    let account = server.account();
    let (_, denied) = server.login(&account, "error=access_denied").await;
    assert!(denied.unwrap_err().contains("не разрешили"));
    server.script.lock().unwrap().audience = Some("чужое приложение".into());
    assert!(server.login(&account, OK).await.1.is_err());
    assert!(!account.status().unwrap().signed_in);

    server.script.lock().unwrap().audience = None;
    server.script.lock().unwrap().scope = "openid".into();
    assert!(!server.login(&account, OK).await.1.unwrap().plan);
    assert!(account
        .access_token(None)
        .await
        .unwrap_err()
        .contains("не разрешён"));
    let (again, _) = server.login(&account, OK).await;
    assert_eq!(again["prompt"], "consent");
}

#[tokio::test]
async fn refreshes_once_and_keeps_the_login_on_temporary_errors() {
    let server = Server::start().await;
    let account = server.account();
    server.script.lock().unwrap().expires_in = 1;
    server.login(&account, OK).await.1.unwrap();
    server.script.lock().unwrap().expires_in = 3600;
    let (a, b) = tokio::join!(account.access_token(None), account.access_token(None));
    assert_eq!(
        (a.unwrap(), b.unwrap()),
        ("access-2".into(), "access-2".into())
    );

    server.script.lock().unwrap().refresh_error = Some("server_error");
    assert!(account.access_token(Some("access-2")).await.is_err());
    assert!(account.status().unwrap().signed_in);
    server.script.lock().unwrap().refresh_error = Some("invalid_grant");
    assert!(account.access_token(Some("access-2")).await.is_err());
    assert!(!account.status().unwrap().signed_in);
}

fn message(role: &str, text: &str) -> ChatMessage {
    ChatMessage {
        role: role.into(),
        content: text.into(),
        tool_calls: None,
        tool_call_id: None,
        tool_name: None,
        images: Vec::new(),
    }
}

#[tokio::test]
async fn streams_text_tools_and_errors() {
    let server = Server::start().await;
    let account = server.account();
    server.login(&account, OK).await.1.unwrap();
    server.script.lock().unwrap().reject_token = Some("access-1".into());
    let provider = ChatGptProvider::new(account, "gpt-a".into(), 5);
    assert_eq!(provider.list_models().await.unwrap(), ["gpt-a"]);

    let call = ToolCallRequest {
        id: "call_1".into(),
        name: "read_file".into(),
        arguments: "{}".into(),
    };
    let mut question = message("user", "что тут?");
    question.images.push(Image {
        media_type: "image/png".into(),
        data: "QUJD".into(),
        width: 1,
        height: 1,
    });
    let mut asked = message("assistant", "");
    asked.tool_calls = Some(vec![call.clone()]);
    let mut result = message("tool", "текст файла");
    result.tool_call_id = Some("call_1".into());
    let tool = ToolDefinition {
        name: "read_file".into(),
        description: "d".into(),
        parameters: json!({ "type": "object" }),
    };
    let run = |events: String| {
        server.script.lock().unwrap().stream = events;
        let messages = vec![question.clone(), asked.clone(), result.clone()];
        let (provider, tools) = (&provider, vec![tool.clone()]);
        async move {
            let (tx, mut rx) = mpsc::unbounded_channel();
            let result = provider
                .stream_chat(messages, tools, Some("правила".into()), tx)
                .await;
            let mut chunks = Vec::new();
            while let Some(chunk) = rx.recv().await {
                chunks.push(format!("{chunk:?}"));
            }
            (result, chunks)
        }
    };
    let text = r#"data: {"type":"response.output_text.delta","delta":"Привет"}"#;
    let tool_call = r#"data: {"type":"response.output_item.done","item":{"type":"function_call","call_id":"call_2","name":"read_file","arguments":"{}"}}"#;
    let done = r#"data: {"type":"response.completed","response":{"usage":{"input_tokens":20,"output_tokens":3}}}"#;

    let (ok, chunks) = run(format!("{text}\n\n{tool_call}\n\n{done}\n\n")).await;
    ok.unwrap();
    assert_eq!(chunks.len(), 4);
    assert!(chunks[0].contains("Привет") && chunks[1].contains("20"));
    assert!(chunks[2].contains("call_2"));
    let body: Value = serde_json::from_str(&server.requests("POST /v1/responses")[0].1).unwrap();
    assert_eq!(
        (&body["store"], &body["stream"]),
        (&json!(false), &json!(true))
    );
    assert_eq!(body["instructions"], "правила");
    assert_eq!(body["tools"][0]["name"], "read_file");
    assert!(body.get("max_output_tokens").is_none() && body.get("temperature").is_none());
    let input = body["input"].as_array().unwrap();
    assert_eq!(input.len(), 3);
    assert_eq!(
        input[0]["content"][1]["image_url"],
        "data:image/png;base64,QUJD"
    );
    assert_eq!(input[1]["type"], "function_call");
    assert_eq!(input[2]["output"], "текст файла");

    // Без response.completed вызовы инструментов не выполняются.
    let (cut, chunks) = run(format!("{text}\n\n{tool_call}\n\n")).await;
    assert!(cut.is_err() && chunks.len() == 1);
    let failed = r#"data: {"type":"response.failed","response":{"error":{"code":"subscription_sharing_usage_limit_exceeded","message":"m"}}}"#;
    assert!(run(format!("{failed}\n\n"))
        .await
        .0
        .unwrap_err()
        .contains("Лимит подписки"));
}
