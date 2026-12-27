import { invoke } from "@tauri-apps/api/core";
import type {
  AppSettings,
  AttachedFile,
  ChatGptStatus,
  ChatImage,
  ChatSummary,
  FileDiff,
  McpServerStatus,
  ModelProfile,
  ProfileInput,
  ProjectRules,
  ProviderProtocol,
  StoredMessage,
  TaskChanges,
  UndoResult,
} from "./types";

export const api = {
  checkUpdate: () => invoke<string | null>("check_update"),
  installUpdate: (version: string) => invoke<void>("install_update", { version }),
  listProfiles: () => invoke<ModelProfile[]>("list_profiles"),
  saveProfile: (input: ProfileInput) =>
    invoke<ModelProfile>("save_profile", { input }),
  deleteProfile: (id: string) => invoke<void>("delete_profile", { id }),
  setActiveProfile: (id: string) =>
    invoke<void>("set_active_profile", { id }),
  fetchProviderModels: (
    protocol: ProviderProtocol,
    baseUrl: string,
    apiKey: string
  ) =>
    invoke<string[]>("fetch_provider_models", { protocol, baseUrl, apiKey }),

  listChats: () => invoke<ChatSummary[]>("list_chats"),
  createChat: (title?: string, workspacePath?: string | null) =>
    invoke<ChatSummary>("create_chat", {
      title: title ?? null,
      workspacePath: workspacePath ?? null,
    }),
  deleteChat: (id: string) => invoke<void>("delete_chat", { id }),
  updateChatWorkspace: (id: string, workspacePath: string | null) =>
    invoke<void>("update_chat_workspace", { id, workspacePath }),
  getChatMessages: (chatId: string) =>
    invoke<StoredMessage[]>("get_chat_messages", { chatId }),

  sendMessage: (
    chatId: string,
    content: string,
    autoApproveEdits = false,
    images: ChatImage[] = []
  ) =>
    invoke<void>("send_message", {
      chatId,
      content,
      autoApproveEdits,
      images,
    }),
  retryMessage: (chatId: string, autoApproveEdits: boolean) =>
    invoke<void>("retry_message", { chatId, autoApproveEdits }),
  readAttachedFile: (workspace: string, path: string) =>
    invoke<AttachedFile>("read_attached_file", { workspace, path }),
  suggestFiles: (workspace: string, query: string) =>
    invoke<string[]>("suggest_files", { workspace, query }),
  getProjectRules: (workspace: string) =>
    invoke<ProjectRules | null>("get_project_rules", { workspace }),
  chatGptStatus: () => invoke<ChatGptStatus>("chatgpt_status"),
  chatGptLogin: () => invoke<ChatGptStatus>("chatgpt_login"),
  chatGptCancelLogin: () => invoke<void>("chatgpt_cancel_login"),
  chatGptLogout: () => invoke<boolean>("chatgpt_logout"),
  chatGptOpenUsage: () => invoke<void>("chatgpt_open_usage"),
  prepareImage: (data: string) => invoke<ChatImage>("prepare_image", { data }),
  getImage: (id: number) => invoke<ChatImage>("get_image", { id }),
  listTaskChanges: (chatId: string) =>
    invoke<TaskChanges[]>("list_task_changes", { chatId }),
  getTaskDiff: (taskId: string, path: string) =>
    invoke<FileDiff>("get_task_diff", { taskId, path }),
  undoTask: (chatId: string, taskId: string) =>
    invoke<UndoResult[]>("undo_task", { chatId, taskId }),
  cancelGeneration: (chatId: string) => invoke<void>("cancel_generation", { chatId }),
  respondToolApproval: (approvalId: string, approved: boolean) =>
    invoke<void>("respond_tool_approval", { approvalId, approved }),

  getSettings: () => invoke<AppSettings>("get_settings"),
  saveSettings: (settings: AppSettings) =>
    invoke<void>("save_settings", { settings }),
  reloadMcpServers: (configJson: string) =>
    invoke<McpServerStatus[]>("reload_mcp_servers", { configJson }),
  getMcpStatus: () => invoke<McpServerStatus[]>("get_mcp_status"),
};
