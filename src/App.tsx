import { Updates } from "./components/Updates";
import { useCallback, useEffect, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { api } from "./api";
import type {
  AppSettings,
  ApprovalRequest,
  AttachedFile,
  ChatDeltaEvent,
  ChatDoneEvent,
  ChatErrorEvent,
  ChatImage,
  ChatSummary,
  McpServerStatus,
  ModelProfile,
  StoredMessage,
  ToolResultEvent,
} from "./types";
import { Titlebar } from "./components/Titlebar";
import { Sidebar } from "./components/Sidebar";
import { ChatView } from "./components/ChatView";
import { SettingsModal } from "./components/SettingsModal";

type ChatState = {
  streamingText: string;
  isGenerating: boolean;
  pendingApprovals: ApprovalRequest[];
  errorText: string | null;
};

const idle: ChatState = {
  streamingText: "",
  isGenerating: false,
  pendingApprovals: [],
  errorText: null,
};

export function App() {
  const [profiles, setProfiles] = useState<ModelProfile[]>([]);
  const [chats, setChats] = useState<ChatSummary[]>([]);
  const [activeChatId, setActiveChatId] = useState<string | null>(null);
  const [messages, setMessages] = useState<StoredMessage[]>([]);
  const [sessions, setSessions] = useState<Record<string, ChatState>>({});
  const { streamingText, isGenerating, pendingApprovals, errorText } =
    (activeChatId && sessions[activeChatId]) || idle;
  const updateChat = useCallback((id: string, change: (state: ChatState) => ChatState) => {
    setSessions(prev => ({ ...prev, [id]: change(prev[id] ?? idle) }));
  }, []);
  const selected = useRef<string | null>(null);
  const historyRequest = useRef(0);
  const [settings, setSettings] = useState<AppSettings>({
    theme: "dark",
    mcpConfig: '{\n  "mcpServers": {}\n}',
    shell: "powershell",
    autoApproveReads: true,
    systemPrompt: "",
  });
  const [mcpStatuses, setMcpStatuses] = useState<McpServerStatus[]>([]);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [settingsTab, setSettingsTab] = useState<
    "profiles" | "mcp" | "general"
  >("profiles");
  const [sidebarOpen, setSidebarOpen] = useState(true);
  const [autoApproveEdits, setAutoApproveEdits] = useState(false);

  const activeChat = chats.find((c) => c.id === activeChatId) ?? null;
  const activeProfile = profiles.find((p) => p.isActive) ?? null;

  // Apply theme class to <html>: dark is default, .light enables light mode
  useEffect(() => {
    const root = document.documentElement;
    if (settings.theme === "light") {
      root.classList.add("light");
    } else {
      root.classList.remove("light");
    }
  }, [settings.theme]);

  // Ctrl+B shortcut to toggle sidebar
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "b") {
        e.preventDefault();
        setSidebarOpen((v) => !v);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  const loadProfiles = useCallback(async () => {
    const list = await api.listProfiles();
    setProfiles(list);
  }, []);

  const loadChats = useCallback(async () => {
    const list = await api.listChats();
    setChats(list);
    return list;
  }, []);

  const loadMessages = useCallback(async (chatId: string) => {
    if (selected.current !== chatId) return;
    const request = ++historyRequest.current;
    const msgs = await api.getChatMessages(chatId);
    if (request === historyRequest.current && selected.current === chatId) {
      setMessages(msgs);
    }
  }, []);

  const selectChat = useCallback((id: string) => {
    selected.current = id;
    setActiveChatId(id);
    setMessages([]);
    void loadMessages(id);
  }, [loadMessages]);

  // Initial load
  useEffect(() => {
    let disposed = false;
    (async () => {
      const [s, , chatList, mcp] = await Promise.all([
        api.getSettings(),
        loadProfiles(),
        loadChats(),
        api.getMcpStatus(),
      ]);
      if (disposed) return;
      setSettings(s);
      setMcpStatuses(mcp);

      if (chatList.length > 0) {
        selectChat(chatList[0].id);
      } else {
        const created = await api.createChat();
        setChats([created]);
        selectChat(created.id);
      }
    })();
    return () => { disposed = true; };
  }, [loadChats, selectChat, loadProfiles]);

  // Listen to Tauri streaming events
  useEffect(() => {
    let mounted = true;
    const subscriptions = [
      listen<ChatDeltaEvent>("chat:delta", ({ payload }) => {
        if (mounted) updateChat(payload.chatId, state => ({
          ...state, streamingText: state.streamingText + payload.delta,
        }));
      }),
      listen<ApprovalRequest>("chat:approval-request", ({ payload }) => {
        if (mounted) updateChat(payload.chatId, state => ({
          ...state, pendingApprovals: [...state.pendingApprovals, payload],
        }));
      }),
      listen<ToolResultEvent>("chat:tool-result", ({ payload }) => {
        if (!mounted) return;
        updateChat(payload.chatId, state => ({ ...state, streamingText: "" }));
        void loadMessages(payload.chatId);
      }),
      listen<ChatDoneEvent>("chat:done", ({ payload }) => {
        if (!mounted) return;
        updateChat(payload.chatId, () => idle);
        void loadMessages(payload.chatId);
        void loadChats();
      }),
      listen<ChatErrorEvent>("chat:error", ({ payload }) => {
        if (!mounted) return;
        updateChat(payload.chatId, () => ({ ...idle, errorText: payload.error }));
        void loadMessages(payload.chatId);
        void loadChats();
      }),
    ];
    return () => {
      mounted = false;
      for (const subscription of subscriptions) void subscription.then(remove => remove());
    };
  }, [loadChats, loadMessages, updateChat]);

  const handleNewChat = async () => {
    const created = await api.createChat(
      undefined,
      activeChat?.workspacePath ?? null
    );
    setChats((prev) => [created, ...prev]);
    selectChat(created.id);
  };

  const handleDeleteChat = async (id: string) => {
    if (sessions[id]?.isGenerating) return;
    await api.deleteChat(id);
    setSessions(prev => {
      const next = { ...prev };
      delete next[id];
      return next;
    });
    const updated = await loadChats();
    if (selected.current === id) {
      if (updated.length > 0) {
        selectChat(updated[0].id);
      } else {
        const created = await api.createChat();
        setChats([created]);
        selectChat(created.id);
      }
    }
  };

  const handlePickWorkspace = async () => {
    const selected = await open({
      directory: true,
      multiple: false,
      title: "Выберите рабочую папку (Workspace)",
    });
    if (typeof selected === "string" && activeChatId) {
      await api.updateChatWorkspace(activeChatId, selected);
      await loadChats();
    }
  };

  const handleSendMessage = async (
    text: string,
    attachments: AttachedFile[],
    images: ChatImage[] = []
  ) => {
    if (!activeChatId) return;
    ++historyRequest.current;
    updateChat(activeChatId, () => ({ ...idle, isGenerating: true }));

    let fullPrompt = text;
    if (attachments.length > 0) {
      const filesBlock = attachments
        .map((a) => `--- Файл: ${a.path} ---\n\`\`\`\n${a.content}\n\`\`\``)
        .join("\n\n");
      fullPrompt = text ? `${text}\n\n${filesBlock}` : filesBlock;
    }

    const tempMsg: StoredMessage = {
      id: `temp-${Date.now()}`,
      chatId: activeChatId,
      role: "user",
      content: fullPrompt,
      toolCallsJson: null,
      toolCallId: null,
      toolName: null,
      createdAt: new Date().toISOString(),
      imageIds: [],
      images,
    };
    if (!["/compact", "/restore"].includes(fullPrompt.trim())) setMessages((prev) => [...prev, tempMsg]);

    try {
      await api.sendMessage(activeChatId, fullPrompt, autoApproveEdits, images);
    } catch (err) {
      updateChat(activeChatId, () => ({ ...idle, errorText: String(err) }));
    }
  };

  const handleRespondApproval = async (
    approvalId: string,
    approved: boolean
  ) => {
    if (!activeChatId) return;
    await api.respondToolApproval(approvalId, approved);
    updateChat(activeChatId, state => ({
      ...state, pendingApprovals: state.pendingApprovals.filter(r => r.approvalId !== approvalId),
    }));
  };

  const handleToggleTheme = async () => {
    const nextTheme = settings.theme === "dark" ? "light" : "dark";
    const next = { ...settings, theme: nextTheme as "light" | "dark" };
    setSettings(next);
    await api.saveSettings(next);
  };

  const handleSaveSettings = async (next: AppSettings) => {
    setSettings(next);
    await api.saveSettings(next);
  };

  const handleReloadMcp = async (configJson: string) => {
    const statuses = await api.reloadMcpServers(configJson);
    setMcpStatuses(statuses);
    setSettings((prev) => ({ ...prev, mcpConfig: configJson }));
  };

  const handleOpenSettings = (
    tab: "profiles" | "mcp" | "general" = "profiles"
  ) => {
    setSettingsTab(tab);
    setSettingsOpen(true);
  };

  return (
    <div className="flex h-screen w-screen flex-col overflow-hidden bg-[var(--bg-canvas)] text-[var(--text-primary)]">
      <Titlebar
        profiles={profiles}
        sidebarOpen={sidebarOpen}
        autoApproveEdits={autoApproveEdits}
        onToggleSidebar={() => setSidebarOpen((v) => !v)}
        onSelectProfile={async (id) => {
          await api.setActiveProfile(id);
          await loadProfiles();
        }}
        onToggleAutoApproveEdits={() => setAutoApproveEdits((v) => !v)}
        onOpenSettings={() => handleOpenSettings("profiles")}
      />

      <Updates />
      <div className="flex min-h-0 flex-1 overflow-hidden">
        <Sidebar
          open={sidebarOpen}
          chats={chats}
          activeChatId={activeChatId}
          activeChatWorkspace={activeChat?.workspacePath ?? null}
          mcpStatuses={mcpStatuses}
          theme={settings.theme}
          onNewChat={handleNewChat}
          onSelectChat={selectChat}
          sessions={sessions}
          onDeleteChat={handleDeleteChat}
          onPickWorkspace={handlePickWorkspace}
          onToggleTheme={handleToggleTheme}
          onOpenSettings={handleOpenSettings}
        />

        <ChatView
          chat={activeChat}
          messages={messages}
          streamingText={streamingText}
          isGenerating={isGenerating}
          pendingApprovals={pendingApprovals}
          errorText={errorText}
          activeProfile={activeProfile}
          workspacePath={activeChat?.workspacePath ?? null}
          onSendMessage={handleSendMessage}
          onCancel={() => activeChatId && void api.cancelGeneration(activeChatId)}
          onRespondApproval={handleRespondApproval}
          onOpenSettings={handleOpenSettings}
        />
      </div>

      {settingsOpen && (
        <SettingsModal
          initialTab={settingsTab}
          profiles={profiles}
          settings={settings}
          mcpStatuses={mcpStatuses}
          onClose={() => setSettingsOpen(false)}
          onRefreshProfiles={loadProfiles}
          onSaveSettings={handleSaveSettings}
          onReloadMcp={handleReloadMcp}
        />
      )}
    </div>
  );
}

export default App;
