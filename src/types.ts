export type ProviderProtocol = "openai_compat" | "anthropic";

export interface ModelProfile {
  id: string;
  name: string;
  protocol: ProviderProtocol;
  baseUrl: string;
  apiKey: string;
  model: string;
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
}

export interface ChatSummary {
  id: string;
  title: string;
  workspacePath: string | null;
  profileId: string | null;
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

export interface ChatErrorEvent {
  chatId: string;
  error: string;
}
