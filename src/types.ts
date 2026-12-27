export type ProviderProtocol = "openai_compat" | "anthropic" | "chatgpt";

export interface ChatGptStatus {
  signedIn: boolean;
  email: string | null;
  /** Пользователь разрешил тратить подписку на запросы Jesse. */
  plan: boolean;
}

export interface ModelProfile {
  id: string;
  name: string;
  protocol: ProviderProtocol;
  baseUrl: string;
  apiKey: string;
  /** Ключ сохранён, но расшифровать его не удалось. */
  keyError: boolean;
  model: string;
  options: ModelOptions;
  isActive: boolean;
  createdAt: string;
}

export interface ProfileInput {
  id?: string;
  name: string;
  protocol: ProviderProtocol;
  baseUrl: string;
  apiKey: string;
  model: string;
  options: ModelOptions;
}

export interface ChatSummary {
  id: string;
  title: string;
  workspacePath: string | null;
  profileId: string | null;
  usage: Usage;
  compactBefore: number;
  createdAt: string;
  updatedAt: string;
}

export interface StoredMessage {
  id: string;
  chatId: string;
  role: "user" | "assistant" | "tool" | "system";
  content: string;
  toolCallsJson: string | null;
  toolCallId: string | null;
  toolName: string | null;
  createdAt: string;
  imageIds: number[];
  /** Только у ещё не сохранённого сообщения. */
  images?: ChatImage[];
}

export interface AppSettings {
  theme: "light" | "dark";
  mcpConfig: string;
  shell: "powershell" | "cmd";
  autoApproveReads: boolean;
  systemPrompt: string;
}

export interface McpServerStatus {
  name: string;
  connected: boolean;
  toolsCount: number;
  tools: string[];
  error: string | null;
}

export interface ApprovalRequest {
  chatId: string;
  approvalId: string;
  toolName: string;
  arguments: string;
  oldContent: string | null;
  newContent: string | null;
  command: string | null;
  cwd: string | null;
}

export interface ChatDeltaEvent {
  chatId: string;
  delta: string;
}

export interface ToolCallEvent {
  chatId: string;
  toolCallId: string;
  name: string;
  arguments: string;
}

export interface ToolResultEvent {
  chatId: string;
  toolCallId: string;
  name: string;
  output: string;
  isError: boolean;
}

export interface ChatDoneEvent {
  chatId: string;
}

export interface ErrorView {
  title: string;
  hint: string | null;
  /** Исходный текст ошибки сервиса. */
  details: string | null;
}

export interface ChatErrorEvent {
  chatId: string;
  error: ErrorView;
}

export interface ModelOptions {
  window: number;
  maxOutput: number;
  timeout: number;
  temperature: number | null;
  inputPrice: number | null;
  outputPrice: number | null;
  requestUsage: boolean;
  prompt: string;
  images: boolean;
}

export interface Usage {
  requests: number;
  input: number;
  output: number;
  lastInput: number;
  lastCost: number | null;
  window: number;
  omitted: number;
  cost: number | null;
  estimated: boolean;
}

export interface ChatImage {
  mediaType: string;
  /** Содержимое в base64. */
  data: string;
  width: number;
  height: number;
}

export interface AttachedFile {
  path: string;
  name: string;
  content: string;
}

export interface TaskFile {
  path: string;
  created: boolean;
  reverted: boolean;
}

export interface TaskChanges {
  taskId: string;
  files: TaskFile[];
}

export interface FileDiff {
  before: string;
  after: string;
}

export interface UndoResult {
  path: string;
  error: string | null;
}

export interface ProjectRules {
  name: string;
  content: string;
  truncated: boolean;
}
