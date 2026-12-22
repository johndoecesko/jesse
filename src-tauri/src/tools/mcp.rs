use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::{oneshot, Mutex};

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Deserialize)]
pub struct McpConfigFile {
    #[serde(rename = "mcpServers", default)]
    pub mcp_servers: HashMap<String, McpServerConfig>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct McpServerConfig {
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub env: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpToolInfo {
    pub server_name: String,
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpServerStatus {
    pub name: String,
    pub connected: bool,
    pub tools_count: usize,
    pub tools: Vec<String>,
    pub error: Option<String>,
}

type PendingMap = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>>;

pub struct McpClient {
    stdin: Mutex<ChildStdin>,
    pending: PendingMap,
    next_id: AtomicU64,
    child: Mutex<Child>,
    pub tools: Vec<McpToolInfo>,
}

impl McpClient {
    pub async fn connect(server_name: &str, cfg: &McpServerConfig) -> Result<Self, String> {
        let mut cmd = build_command(cfg);
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());

        for (k, v) in &cfg.env {
            cmd.env(k, v);
        }

        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Не удалось запустить MCP-сервер '{server_name}': {e}"))?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "Не удалось открыть stdin MCP-сервера".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "Не удалось открыть stdout MCP-сервера".to_string())?;

        let pending: PendingMap = Arc::new(Mutex::new(HashMap::new()));
        let pending_clone = Arc::clone(&pending);

        tokio::spawn(async move {
            let mut reader = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(val) = serde_json::from_str::<Value>(trimmed) else {
                    continue;
                };
                if let Some(id) = val.get("id").and_then(|v| v.as_u64()) {
                    if let Some(tx) = pending_clone.lock().await.remove(&id) {
                        if let Some(err) = val.get("error") {
                            let msg = err
                                .get("message")
                                .and_then(|m| m.as_str())
                                .unwrap_or("Ошибка JSON-RPC")
                                .to_string();
                            let _ = tx.send(Err(msg));
                        } else {
                            let result = val.get("result").cloned().unwrap_or(Value::Null);
                            let _ = tx.send(Ok(result));
                        }
                    }
                }
            }
        });

        let mut client = Self {
            stdin: Mutex::new(stdin),
            pending,
            next_id: AtomicU64::new(1),
            child: Mutex::new(child),
            tools: Vec::new(),
        };

        client
            .request(
                "initialize",
                json!({
                    "protocolVersion": "2024-11-05",
                    "capabilities": {},
                    "clientInfo": {
                        "name": "Jesse",
                        "version": "0.1.0"
                    }
                }),
            )
            .await?;

        client
            .notify("notifications/initialized", json!({}))
            .await?;

        let tools_res = client.request("tools/list", json!({})).await?;
        let mut parsed_tools = Vec::new();
        if let Some(arr) = tools_res.get("tools").and_then(|t| t.as_array()) {
            for t in arr {
                let name = t
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                if name.is_empty() {
                    continue;
                }
                let description = t
                    .get("description")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let input_schema = t
                    .get("inputSchema")
                    .cloned()
                    .unwrap_or_else(|| json!({"type": "object", "properties": {}}));
                parsed_tools.push(McpToolInfo {
                    server_name: server_name.to_string(),
                    name,
                    description,
                    input_schema,
                });
            }
        }
        client.tools = parsed_tools;
        Ok(client)
    }

    async fn send_json(&self, payload: &Value) -> Result<(), String> {
        let mut line = serde_json::to_string(payload).map_err(|e| e.to_string())?;
        line.push('\n');
        let mut stdin = self.stdin.lock().await;
        stdin
            .write_all(line.as_bytes())
            .await
            .map_err(|e| format!("Ошибка записи в stdin MCP: {e}"))?;
        stdin
            .flush()
            .await
            .map_err(|e| format!("Ошибка flush stdin MCP: {e}"))?;
        Ok(())
    }

    async fn notify(&self, method: &str, params: Value) -> Result<(), String> {
        self.send_json(&json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params
        }))
        .await
    }

    pub async fn request(&self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().await.insert(id, tx);

        if let Err(e) = self
            .send_json(&json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": method,
                "params": params
            }))
            .await
        {
            self.pending.lock().await.remove(&id);
            return Err(e);
        }

        tokio::time::timeout(Duration::from_secs(30), rx)
            .await
            .map_err(|_| format!("Таймаут ответа MCP на '{method}'"))?
            .map_err(|_| "Канал ответа MCP закрыт".to_string())?
    }

    pub async fn call_tool(&self, tool_name: &str, args: Value) -> Result<String, String> {
        let res = self
            .request(
                "tools/call",
                json!({
                    "name": tool_name,
                    "arguments": args
                }),
            )
            .await?;

        if let Some(arr) = res.get("content").and_then(|c| c.as_array()) {
            let mut parts = Vec::new();
            for item in arr {
                if let Some(text) = item.get("text").and_then(|t| t.as_str()) {
                    parts.push(text.to_string());
                } else {
                    parts.push(item.to_string());
                }
            }
            Ok(parts.join("\n"))
        } else {
            Ok(res.to_string())
        }
    }

    pub async fn shutdown(&self) {
        let mut child = self.child.lock().await;
        let _ = child.kill().await;
    }
}

fn build_command(cfg: &McpServerConfig) -> Command {
    #[cfg(windows)]
    {
        let lower = cfg.command.to_lowercase();
        if matches!(lower.as_str(), "npx" | "npm" | "pnpm" | "yarn")
            || lower.ends_with(".cmd")
            || lower.ends_with(".bat")
        {
            let mut c = Command::new("cmd.exe");
            c.arg("/C").arg(&cfg.command).args(&cfg.args);
            return c;
        }
    }
    let mut c = Command::new(&cfg.command);
    c.args(&cfg.args);
    c
}

pub struct McpManager {
    clients: Mutex<HashMap<String, Arc<McpClient>>>,
    statuses: Mutex<Vec<McpServerStatus>>,
}

impl McpManager {
    pub fn new() -> Self {
        Self {
            clients: Mutex::new(HashMap::new()),
            statuses: Mutex::new(Vec::new()),
        }
    }

    pub async fn reload_from_json(&self, config_json: &str) -> Result<Vec<McpServerStatus>, String> {
        let parsed: McpConfigFile = serde_json::from_str(config_json)
            .map_err(|e| format!("Некорректный JSON конфигурации mcpServers: {e}"))?;

        // Shutdown existing servers
        {
            let mut old = self.clients.lock().await;
            for (_, client) in old.drain() {
                client.shutdown().await;
            }
        }

        let mut new_clients = HashMap::new();
        let mut new_statuses = Vec::new();

        for (name, cfg) in parsed.mcp_servers {
            match McpClient::connect(&name, &cfg).await {
                Ok(client) => {
                    let tool_names: Vec<String> =
                        client.tools.iter().map(|t| t.name.clone()).collect();
                    new_statuses.push(McpServerStatus {
                        name: name.clone(),
                        connected: true,
                        tools_count: tool_names.len(),
                        tools: tool_names,
                        error: None,
                    });
                    new_clients.insert(name, Arc::new(client));
                }
                Err(err) => {
                    new_statuses.push(McpServerStatus {
                        name,
                        connected: false,
                        tools_count: 0,
                        tools: Vec::new(),
                        error: Some(err),
                    });
                }
            }
        }

        *self.clients.lock().await = new_clients;
        new_statuses.sort_by(|a, b| a.name.cmp(&b.name));
        *self.statuses.lock().await = new_statuses.clone();

        Ok(new_statuses)
    }

    pub async fn get_statuses(&self) -> Vec<McpServerStatus> {
        self.statuses.lock().await.clone()
    }

    pub async fn list_all_tools(&self) -> Vec<McpToolInfo> {
        let clients = self.clients.lock().await;
        let mut out = Vec::new();
        for client in clients.values() {
            out.extend(client.tools.clone());
        }
        out
    }

    pub async fn call_tool(
        &self,
        server_name: &str,
        tool_name: &str,
        args: Value,
    ) -> Result<String, String> {
        let client = {
            let clients = self.clients.lock().await;
            clients
                .get(server_name)
                .cloned()
                .ok_or_else(|| format!("MCP-сервер '{server_name}' не подключён"))?
        };
        client.call_tool(tool_name, args).await
    }
}
