import { Updates } from "./Updates";
import { ChatGptAccount } from "./ChatGptAccount";
import React, { useState } from "react";
import {
  CheckCircle2,
  Loader2,
  Plus,
  RefreshCw,
  Trash2,
  X,
  XCircle,
} from "lucide-react";
import type {
  AppSettings,
  McpServerStatus,
  ModelProfile,
  ModelOptions,
  ProfileInput,
  ProviderProtocol,
} from "../types";
import { api } from "../api";

const PROTOCOLS: Record<ProviderProtocol, string> = {
  openai_compat: "OpenAI-совместимый",
  anthropic: "Anthropic Messages",
  chatgpt: "Подписка ChatGPT",
};
const CHATGPT_URL = "https://api.openai.com/v1";

const defaults: ModelOptions = {
  window: 32768, maxOutput: 4096, timeout: 120, temperature: null,
  inputPrice: null, outputPrice: null, requestUsage: false, prompt: "", images: true,
};

const fields = [
  ["window", "Окно контекста", 1024, 10000000, 1],
  ["maxOutput", "Лимит ответа", 1, 9999999, 1],
  ["timeout", "Таймаут, сек.", 5, 3600, 1],
  ["temperature", "Температура", 0, 1, "any"],
  ["inputPrice", "Вход, $ за 1 млн", 0, 1000000, "any"],
  ["outputPrice", "Выход, $ за 1 млн", 0, 1000000, "any"],
] as const;

interface SettingsModalProps {
  initialTab?: "profiles" | "mcp" | "general";
  profiles: ModelProfile[];
  settings: AppSettings;
  mcpStatuses: McpServerStatus[];
  onClose: () => void;
  onRefreshProfiles: () => Promise<void>;
  onSaveSettings: (next: AppSettings) => Promise<void>;
  onReloadMcp: (configJson: string) => Promise<void>;
}

const PRESETS: Array<{
  label: string;
  name: string;
  protocol: ProviderProtocol;
  baseUrl: string;
  model: string;
  hint: string;
}> = [
  {
    label: "Kraber",
    name: "Kraber",
    protocol: "anthropic",
    baseUrl: "https://api.kraber.dev",
    model: "claude-sonnet-4-5",
    hint: "Указывайте без /v1 на конце",
  },
  {
    label: "OpenRouter",
    name: "OpenRouter",
    protocol: "openai_compat",
    baseUrl: "https://openrouter.ai/api/v1",
    model: "anthropic/claude-3.5-sonnet",
    hint: "Поддерживает загрузку списка моделей",
  },
  {
    label: "DeepSeek",
    name: "DeepSeek",
    protocol: "openai_compat",
    baseUrl: "https://api.deepseek.com/v1",
    model: "deepseek-chat",
    hint: "Ключ из личного кабинета",
  },
  {
    label: "Ollama (локально)",
    name: "Ollama",
    protocol: "openai_compat",
    baseUrl: "http://localhost:11434/v1",
    model: "llama3.2",
    hint: "API-ключ можно оставить пустым",
  },
];

const DEFAULT_MCP_TEMPLATE = `{
  "mcpServers": {
    "filesystem": {
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-filesystem", "C:\\\\Projects"]
    }
  }
}`;

export const SettingsModal: React.FC<SettingsModalProps> = ({
  initialTab = "profiles",
  profiles,
  settings,
  mcpStatuses,
  onClose,
  onRefreshProfiles,
  onSaveSettings,
  onReloadMcp,
}) => {
  const [tab, setTab] = useState<"profiles" | "mcp" | "general">(initialTab);

  // Profile form state
  const [editingId, setEditingId] = useState<string | undefined>(undefined);
  const [name, setName] = useState("");
  const [protocol, setProtocol] = useState<ProviderProtocol>("openai_compat");
  const [baseUrl, setBaseUrl] = useState("https://openrouter.ai/api/v1");
  const [apiKey, setApiKey] = useState("");
  const [options, setOptions] = useState(defaults);
  const [model, setModel] = useState("");
  const [loadedModels, setLoadedModels] = useState<string[]>([]);
  const [loadingModels, setLoadingModels] = useState(false);
  const [profileStatus, setProfileStatus] = useState<string | null>(null);

  // MCP state
  const [mcpConfig, setMcpConfig] = useState(settings.mcpConfig);
  const [mcpBusy, setMcpBusy] = useState(false);
  const [mcpError, setMcpError] = useState<string | null>(null);

  // General state
  const [general, setGeneral] = useState<AppSettings>(settings);
  const [generalSaved, setGeneralSaved] = useState(false);

  const applyPreset = (preset: (typeof PRESETS)[number]) => {
    setEditingId(undefined);
    setOptions(defaults);
    setApiKey("");
    setName(preset.name);
    setProtocol(preset.protocol);
    setBaseUrl(preset.baseUrl);
    setModel(preset.model);
    setLoadedModels([]);
    setProfileStatus(preset.hint);
  };

  const editExisting = (p: ModelProfile) => {
    setEditingId(p.id);
    setName(p.name);
    setProtocol(p.protocol);
    setBaseUrl(p.baseUrl);
    setApiKey(p.apiKey);
    setOptions(p.options);
    setModel(p.model);
    setLoadedModels([]);
    setProfileStatus(
      p.keyError
        ? "Ключ этого профиля не удалось расшифровать: он сохранён в другой учётной записи Windows. Введите его заново."
        : null
    );
  };

  const handleFetchModels = async () => {
    setLoadingModels(true);
    setProfileStatus(null);
    try {
      const models = await api.fetchProviderModels(protocol, baseUrl, apiKey);
      setLoadedModels(models);
      if (models.length > 0 && !model) {
        setModel(models[0]);
      }
      setProfileStatus(`Загружено моделей: ${models.length}`);
    } catch (err) {
      setProfileStatus(String(err));
    } finally {
      setLoadingModels(false);
    }
  };

  const handleSaveProfile = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!name.trim() || !baseUrl.trim() || !model.trim()) {
      setProfileStatus("Заполните название, Base URL и модель.");
      return;
    }
    const input: ProfileInput = {
      id: editingId,
      name: name.trim(),
      protocol,
      baseUrl: baseUrl.trim(),
      apiKey: apiKey.trim(),
      model: model.trim(),
      options,
    };
    try {
      await api.saveProfile(input);
    } catch (err) {
      setProfileStatus(String(err));
      return;
    }
    setOptions(defaults);
    await onRefreshProfiles();
    setEditingId(undefined);
    setName("");
    setApiKey("");
    setModel("");
    setProfileStatus("Профиль сохранён.");
  };

  const handleDeleteProfile = async (id: string) => {
    await api.deleteProfile(id);
    await onRefreshProfiles();
    if (editingId === id) {
      setEditingId(undefined);
    }
  };

  const handleSaveMcp = async () => {
    setMcpBusy(true);
    setMcpError(null);
    try {
      await onReloadMcp(mcpConfig);
    } catch (err) {
      setMcpError(String(err));
    } finally {
      setMcpBusy(false);
    }
  };

  const handleSaveGeneral = async () => {
    await onSaveSettings({ ...general, mcpConfig });
    setGeneralSaved(true);
    setTimeout(() => setGeneralSaved(false), 1800);
  };

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-black/60 p-4">
      <div className="flex max-h-[88vh] w-full max-w-3xl flex-col overflow-hidden rounded-[8px] border border-[var(--border-strong)] bg-[var(--bg-surface)]">
        {/* Header */}
        <div className="flex items-center justify-between border-b border-[var(--border-subtle)] px-5 py-3.5">
          <h2 className="text-sm font-semibold text-[var(--text-primary)]">
            Настройки Jesse
          </h2>
          <button
            type="button"
            onClick={onClose}
            className="rounded-[6px] p-1.5 text-[var(--text-secondary)] hover:bg-[var(--bg-elevated)] hover:text-[var(--text-primary)]"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* Tabs */}
        <div className="flex gap-1 border-b border-[var(--border-subtle)] px-5 pt-2">
          {[
            { id: "profiles", label: "Профили моделей" },
            { id: "mcp", label: "MCP-серверы" },
            { id: "general", label: "Общие" },
          ].map((item) => (
            <button
              key={item.id}
              type="button"
              onClick={() =>
                setTab(item.id as "profiles" | "mcp" | "general")
              }
              className={`border-b-2 px-3 py-2 text-xs font-medium ${
                tab === item.id
                  ? "border-[var(--accent)] text-[var(--accent)]"
                  : "border-transparent text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
              }`}
            >
              {item.label}
            </button>
          ))}
        </div>

        {/* Content */}
        <div className="flex-1 overflow-y-auto p-5">
          {tab === "profiles" && (
            <div className="space-y-5">
              <ChatGptAccount onRefreshProfiles={onRefreshProfiles} />
              {profiles.length > 0 && (
                <div className="space-y-2">
                  <h3 className="text-[11px] font-semibold uppercase tracking-[0.06em] text-[var(--text-muted)]">
                    Сохранённые профили
                  </h3>
                  <div className="grid gap-2">
                    {profiles.map((p) => (
                      <div
                        key={p.id}
                        className={`flex items-center justify-between rounded-[8px] border px-3.5 py-2.5 text-xs ${
                          p.isActive
                            ? "border-[var(--accent-border)] bg-[var(--accent-muted)]"
                            : "border-[var(--border-subtle)] bg-[var(--bg-canvas)]"
                        }`}
                      >
                        <div className="min-w-0">
                          <div className="flex items-center gap-2 font-semibold text-[var(--text-primary)]">
                            <span>{p.name}</span>
                            {p.isActive && (
                              <span className="rounded-[4px] bg-[var(--accent)] px-1.5 py-0.5 text-[10px] font-semibold text-[var(--accent-foreground)]">
                                Активный
                              </span>
                            )}
                          </div>
                          <div className="truncate text-[var(--text-secondary)]">
                            {PROTOCOLS[p.protocol]}
                            {p.protocol !== "chatgpt" && ` • ${p.baseUrl}`} • {p.model}
                          </div>
                        </div>
                        <div className="flex items-center gap-1.5">
                          {!p.isActive && (
                            <button
                              type="button"
                              onClick={async () => {
                                await api.setActiveProfile(p.id);
                                await onRefreshProfiles();
                              }}
                              className="rounded-[6px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-2.5 py-1 text-[var(--text-primary)] hover:border-[var(--accent)]"
                            >
                              Выбрать
                            </button>
                          )}
                          <button
                            type="button"
                            onClick={() => editExisting(p)}
                            className="rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] px-2.5 py-1 text-[var(--text-secondary)] hover:text-[var(--text-primary)]"
                          >
                            Изм.
                          </button>
                          <button
                            type="button"
                            onClick={() => handleDeleteProfile(p.id)}
                            className="rounded-[6px] p-1.5 text-[var(--danger)] hover:bg-[var(--danger-bg)]"
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                          </button>
                        </div>
                      </div>
                    ))}
                  </div>
                </div>
              )}

              {/* Presets */}
              <div>
                <h3 className="mb-2 text-[11px] font-semibold uppercase tracking-[0.06em] text-[var(--text-muted)]">
                  Быстрый шаблон провайдера
                </h3>
                <div className="flex flex-wrap gap-2">
                  {PRESETS.map((preset) => (
                    <button
                      key={preset.label}
                      type="button"
                      onClick={() => applyPreset(preset)}
                      className="rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] px-3 py-1.5 text-xs font-medium text-[var(--text-primary)] hover:border-[var(--accent)]"
                    >
                      + {preset.label}
                    </button>
                  ))}
                </div>
              </div>

              {/* Form */}
              <form
                onSubmit={handleSaveProfile}
                className="space-y-3 rounded-[8px] border border-[var(--border-subtle)] bg-[var(--bg-canvas)] p-4"
              >
                <div className="flex items-center justify-between">
                  <h3 className="text-xs font-semibold text-[var(--text-primary)]">
                    {editingId ? "Редактировать профиль" : "Добавить профиль"}
                  </h3>
                  {editingId && (
                    <button
                      type="button"
                      onClick={() => {
                        setEditingId(undefined);
                        setName("");
                        setApiKey("");
                        setModel("");
                      }}
                      className="text-xs text-[var(--accent)] hover:underline"
                    >
                      Сбросить
                    </button>
                  )}
                </div>

                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                  <div>
                    <label className="mb-1 block text-xs text-[var(--text-secondary)]">
                      Название профиля
                    </label>
                    <input
                      type="text"
                      value={name}
                      onChange={(e) => setName(e.target.value)}
                      placeholder="Например: Kraber"
                      className="w-full rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-surface)] px-3 py-2 text-xs text-[var(--text-primary)] outline-none focus:border-[var(--accent)]"
                    />
                  </div>
                  <div>
                    <label className="mb-1 block text-xs text-[var(--text-secondary)]">
                      Протокол
                    </label>
                    <select
                      value={protocol}
                      onChange={(e) => {
                        const next = e.target.value as ProviderProtocol;
                        setProtocol(next);
                        setLoadedModels([]);
                        if (next === "chatgpt") {
                          setBaseUrl(CHATGPT_URL);
                          setApiKey("");
                        }
                      }}
                      className="w-full rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-surface)] px-3 py-2 text-xs text-[var(--text-primary)] outline-none focus:border-[var(--accent)]"
                    >
                      {Object.entries(PROTOCOLS).map(([value, label]) => (
                        <option key={value} value={value}>
                          {label}
                        </option>
                      ))}
                    </select>
                  </div>
                </div>

                {protocol !== "chatgpt" && (
                  <>
                    <div>
                      <label className="mb-1 block text-xs text-[var(--text-secondary)]">
                        Base URL
                      </label>
                      <input
                        type="text"
                        value={baseUrl}
                        onChange={(e) => setBaseUrl(e.target.value)}
                        placeholder="https://openrouter.ai/api/v1"
                        className="w-full rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-surface)] px-3 py-2 font-mono text-xs text-[var(--text-primary)] outline-none focus:border-[var(--accent)]"
                      />
                    </div>

                    <div>
                      <label className="mb-1 block text-xs text-[var(--text-secondary)]">
                        API-ключ (для Ollama можно оставить пустым)
                      </label>
                      <input
                        type="password"
                        value={apiKey}
                        onChange={(e) => setApiKey(e.target.value)}
                        placeholder="sk-..."
                        className="w-full rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-surface)] px-3 py-2 font-mono text-xs text-[var(--text-primary)] outline-none focus:border-[var(--accent)]"
                      />
                    </div>
                  </>
                )}

                <div>
                  <div className="mb-1 flex items-center justify-between">
                    <label className="text-xs text-[var(--text-secondary)]">
                      Модель
                    </label>
                    <button
                      type="button"
                      onClick={handleFetchModels}
                      disabled={loadingModels}
                      className="inline-flex items-center gap-1 text-xs font-medium text-[var(--accent)] hover:underline disabled:opacity-50"
                    >
                      {loadingModels ? (
                        <Loader2 className="h-3 w-3 animate-spin" />
                      ) : (
                        <RefreshCw className="h-3 w-3" />
                      )}
                      <span>Загрузить список моделей</span>
                    </button>
                  </div>
                  <input
                    type="text"
                    value={model}
                    onChange={(e) => setModel(e.target.value)}
                    placeholder="deepseek-chat / claude-sonnet-4-5"
                    list="jesse-models-datalist"
                    className="w-full rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-surface)] px-3 py-2 font-mono text-xs text-[var(--text-primary)] outline-none focus:border-[var(--accent)]"
                  />
                  {loadedModels.length > 0 && (
                    <datalist id="jesse-models-datalist">
                      {loadedModels.map((m) => (
                        <option key={m} value={m} />
                      ))}
                    </datalist>
                  )}
                </div>

                <details className="rounded-lg border border-[var(--border-subtle)] p-3 text-xs text-[var(--text-secondary)]">
                  <summary className="cursor-pointer font-medium text-[var(--text-primary)]">Контекст, генерация и тарифы</summary>
                  <div className="my-3 grid grid-cols-3 gap-3">
                    {fields.map(([key, label, min, max, step], i) => (
                      <label key={key}>{label}
                        <input type="number" min={min} max={max} step={step} required={i < 3}
                          placeholder={i === 3 ? "По умолчанию" : "Не задано"}
                          value={options[key] ?? ""}
                          onChange={e => setOptions({ ...options, [key]: e.target.value === "" ? null : Number(e.target.value) })}
                          className="mt-1 w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-canvas)] p-2 text-[var(--text-primary)]" />
                      </label>
                    ))}
                  </div>
                  <p className="mb-3">Лимит ответа резервируется внутри окна. Для расчёта стоимости заполните оба тарифа.{protocol === "chatgpt" && " Температуру и лимит ответа подписка ChatGPT не учитывает."}</p>
                  {protocol === "openai_compat" && (
                    <label className="mb-3 flex items-center gap-2">
                      <input type="checkbox" checked={options.requestUsage} onChange={e => setOptions({...options, requestUsage:e.target.checked})} />
                      Запрашивать статистику потока (если шлюз поддерживает stream_options)
                    </label>
                  )}
                  <label className="mb-3 flex items-center gap-2">
                    <input type="checkbox" checked={options.images} onChange={e => setOptions({...options, images:e.target.checked})} />
                    Модель принимает изображения
                  </label>
                  <label>Дополнительная инструкция для модели
                    <textarea rows={2} className="mt-1 w-full rounded-md border border-[var(--border-strong)] bg-[var(--bg-canvas)] p-2"
                      value={options.prompt} onChange={e => setOptions({...options, prompt:e.target.value})} />
                  </label>
                </details>

                {profileStatus && (
                  <div className="text-xs text-[var(--text-secondary)]">
                    {profileStatus}
                  </div>
                )}

                <div className="flex justify-end">
                  <button
                    type="submit"
                    className="inline-flex items-center gap-1.5 rounded-[6px] bg-[var(--accent)] px-4 py-2 text-xs font-medium text-[var(--accent-foreground)] hover:bg-[var(--accent-hover)]"
                  >
                    <Plus className="h-3.5 w-3.5" />
                    <span>
                      {editingId ? "Обновить профиль" : "Сохранить профиль"}
                    </span>
                  </button>
                </div>
              </form>
            </div>
          )}

          {tab === "mcp" && (
            <div className="space-y-4">
              <div className="flex items-center justify-between">
                <p className="text-xs text-[var(--text-secondary)]">
                  Стандартный формат <code className="font-mono">mcpServers</code>{" "}
                  (транспорт <code className="font-mono">stdio</code>).
                </p>
                <button
                  type="button"
                  onClick={() => setMcpConfig(DEFAULT_MCP_TEMPLATE)}
                  className="text-xs text-[var(--accent)] hover:underline"
                >
                  Вставить пример
                </button>
              </div>

              <textarea
                value={mcpConfig}
                onChange={(e) => setMcpConfig(e.target.value)}
                rows={10}
                spellCheck={false}
                className="w-full rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-terminal)] p-3 font-mono text-[13px] text-[var(--text-primary)] outline-none focus:border-[var(--accent)]"
              />

              {mcpError && (
                <div className="rounded-[6px] border border-[var(--danger)]/40 bg-[var(--danger-bg)] p-3 text-xs text-[var(--danger)]">
                  {mcpError}
                </div>
              )}

              <div className="flex justify-end">
                <button
                  type="button"
                  onClick={handleSaveMcp}
                  disabled={mcpBusy}
                  className="inline-flex items-center gap-2 rounded-[6px] bg-[var(--accent)] px-4 py-2 text-xs font-medium text-[var(--accent-foreground)] hover:bg-[var(--accent-hover)] disabled:opacity-50"
                >
                  {mcpBusy && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
                  <span>Сохранить и подключить</span>
                </button>
              </div>

              {mcpStatuses.length > 0 && (
                <div className="space-y-2 pt-2">
                  <h3 className="text-[11px] font-semibold uppercase tracking-[0.06em] text-[var(--text-muted)]">
                    Статус серверов
                  </h3>
                  {mcpStatuses.map((s) => (
                    <div
                      key={s.name}
                      className="rounded-[8px] border border-[var(--border-subtle)] bg-[var(--bg-canvas)] p-3 text-xs"
                    >
                      <div className="flex items-center justify-between">
                        <span className="flex items-center gap-2 font-semibold text-[var(--text-primary)]">
                          {s.connected ? (
                            <CheckCircle2 className="h-4 w-4 text-[var(--success)]" />
                          ) : (
                            <XCircle className="h-4 w-4 text-[var(--danger)]" />
                          )}
                          {s.name}
                        </span>
                        <span className="text-[var(--text-secondary)]">
                          {s.connected
                            ? `Инструментов: ${s.toolsCount}`
                            : "Ошибка"}
                        </span>
                      </div>
                      {s.error && (
                        <p className="mt-1 text-[var(--danger)]">{s.error}</p>
                      )}
                      {s.tools.length > 0 && (
                        <div className="mt-2 flex flex-wrap gap-1">
                          {s.tools.map((t) => (
                            <span
                              key={t}
                              className="rounded-[4px] border border-[var(--border-subtle)] bg-[var(--bg-surface)] px-1.5 py-0.5 font-mono text-[11px] text-[var(--text-secondary)]"
                            >
                              {t}
                            </span>
                          ))}
                        </div>
                      )}
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}

          {tab === "general" && <Updates settings />}
          {tab === "general" && (
            <div className="space-y-4">
              <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                <div>
                  <label className="mb-1 block text-xs font-medium text-[var(--text-secondary)]">
                    Тема интерфейса
                  </label>
                  <select
                    value={general.theme}
                    onChange={(e) =>
                      setGeneral({
                        ...general,
                        theme: e.target.value as "light" | "dark",
                      })
                    }
                    className="w-full rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-canvas)] px-3 py-2 text-xs text-[var(--text-primary)] outline-none focus:border-[var(--accent)]"
                  >
                    <option value="dark">Тёмная (Hazmat Dark)</option>
                    <option value="light">Светлая</option>
                  </select>
                </div>

                <div>
                  <label className="mb-1 block text-xs font-medium text-[var(--text-secondary)]">
                    Терминал по умолчанию
                  </label>
                  <select
                    value={general.shell}
                    onChange={(e) =>
                      setGeneral({
                        ...general,
                        shell: e.target.value as "powershell" | "cmd",
                      })
                    }
                    className="w-full rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-canvas)] px-3 py-2 text-xs text-[var(--text-primary)] outline-none focus:border-[var(--accent)]"
                  >
                    <option value="powershell">PowerShell</option>
                    <option value="cmd">cmd.exe</option>
                  </select>
                </div>
              </div>

              <label className="flex items-center gap-2.5 rounded-[8px] border border-[var(--border-subtle)] bg-[var(--bg-canvas)] p-3 text-xs text-[var(--text-primary)]">
                <input
                  type="checkbox"
                  checked={general.autoApproveReads}
                  onChange={(e) =>
                    setGeneral({
                      ...general,
                      autoApproveReads: e.target.checked,
                    })
                  }
                  className="h-4 w-4 rounded accent-[var(--accent)]"
                />
                <span>
                  Автоматически разрешать чтение файлов, листинг папок и поиск
                  (без подтверждения)
                </span>
              </label>

              <div>
                <label className="mb-1 block text-xs font-medium text-[var(--text-secondary)]">
                  Системный промпт
                </label>
                <textarea
                  value={general.systemPrompt}
                  onChange={(e) =>
                    setGeneral({ ...general, systemPrompt: e.target.value })
                  }
                  rows={5}
                  className="w-full rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-canvas)] p-3 text-xs text-[var(--text-primary)] outline-none focus:border-[var(--accent)]"
                />
              </div>

              <div className="flex items-center justify-end gap-3">
                {generalSaved && (
                  <span className="text-xs text-[var(--success)]">
                    Сохранено!
                  </span>
                )}
                <button
                  type="button"
                  onClick={handleSaveGeneral}
                  className="rounded-[6px] bg-[var(--accent)] px-4 py-2 text-xs font-medium text-[var(--accent-foreground)] hover:bg-[var(--accent-hover)]"
                >
                  Сохранить настройки
                </button>
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
