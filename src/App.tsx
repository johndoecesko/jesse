import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { api } from "./api";
import type {
  AppSettings,
  ApprovalRequest,
  ChatDeltaEvent,
  ChatDoneEvent,
  ChatErrorEvent,
  ChatSummary,
  McpServerStatus,
  ModelProfile,
  StoredMessage,
  ToolResultEvent,
} from "./types";
import { Titlebar } from "./components/Titlebar";
import { Sidebar } from "./components/Sidebar";
import { ChatView, type AttachedFile } from "./components/ChatView";
import { SettingsModal } from "./components/SettingsModal";

export function App() {
  const [profiles, setProfiles] = useState<ModelProfile[]>([]);
  const [chats, setChats] = useState<ChatSummary[]>([]);
  const [activeChatId, setActiveChatId] = useState<string | null>(null);
  const [messages, setMessages] = useState<StoredMessage[]>([]);
  const [streamingText, setStreamingText] = useState("");
  const [isGenerating, setIsGenerating] = useState(false);
  const [pendingApprovals, setPendingApprovals] = useState<ApprovalRequest[]>(
    []
  );
  const [errorText, setErrorText] = useState<string | null>(null);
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
    const msgs = await api.getChatMessages(chatId);
    setMessages(msgs);
  }, []);

  // Initial load
  useEffect(() => {
    (async () => {
      const [s, , chatList, mcp] = await Promise.all([
        api.getSettings(),
        loadProfiles(),
        loadChats(),
        api.getMcpStatus(),
      ]);
      setSettings(s);
      setMcpStatuses(mcp);

      if (chatList.length > 0) {
        setActiveChatId(chatList[0].id);
        await loadMessages(chatList[0].id);
      } else {
        const created = await api.createChat();
        setChats([created]);
        setActiveChatId(created.id);
      }
    })();
  }, [loadChats, loadMessages, loadProfiles]);

  // Listen to Tauri streaming events
  useEffect(() => {
    let mounted = true;
    const unlisteners: Array<() => void> = [];

    const setupListeners = async () => {
      const u1 = await listen<ChatDeltaEvent>("chat:delta", (e) => {
        if (!mounted || e.payload.chatId !== activeChatId) return;
        setStreamingText((prev) => prev + e.payload.delta);
      });
      const u2 = await listen<ApprovalRequest>(
        "chat:approval-request",
        (e) => {
          if (!mounted || e.payload.chatId !== activeChatId) return;
          setPendingApprovals((prev) => [...prev, e.payload]);
        }
      );
      const u3 = await listen<ToolResultEvent>("chat:tool-result", (e) => {
        if (!mounted || e.payload.chatId !== activeChatId) return;
        setStreamingText("");
        void loadMessages(e.payload.chatId);
      });
      const u4 = await listen<ChatDoneEvent>("chat:done", (e) => {
        if (!mounted || e.payload.chatId !== activeChatId) return;
        setStreamingText("");
        setIsGenerating(false);
        setPendingApprovals([]);
        void loadMessages(e.payload.chatId);
        void loadChats();
      });
      const u5 = await listen<ChatErrorEvent>("chat:error", (e) => {
        if (!mounted || e.payload.chatId !== activeChatId) return;
        setStreamingText("");
        setIsGenerating(false);
        setPendingApprovals([]);
        setErrorText(e.payload.error);
        void loadMessages(e.payload.chatId);
      });

      unlisteners.push(u1, u2, u3, u4, u5);
    };

    void setupListeners();

    return () => {
      mounted = false;
      for (const unlisten of unlisteners) {
        unlisten();
      }
    };
  }, [activeChatId, loadChats, loadMessages]);

  const handleNewChat = async () => {
    const created = await api.createChat(
      undefined,
      activeChat?.workspacePath ?? null
    );
    setChats((prev) => [created, ...prev]);
    setActiveChatId(created.id);
    setMessages([]);
    setStreamingText("");
    setErrorText(null);
    setPendingApprovals([]);
  };

  const handleSelectChat = async (id: string) => {
    setActiveChatId(id);
    setStreamingText("");
    setErrorText(null);
    setPendingApprovals([]);
    await loadMessages(id);
  };

  const handleDeleteChat = async (id: string) => {
    await api.deleteChat(id);
    const updated = await loadChats();
    if (activeChatId === id) {
      if (updated.length > 0) {
        setActiveChatId(updated[0].id);
        await loadMessages(updated[0].id);
      } else {
        const created = await api.createChat();
        setChats([created]);
        setActiveChatId(created.id);
        setMessages([]);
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
    attachments: AttachedFile[]
  ) => {
    if (!activeChatId) return;
    setErrorText(null);
    setStreamingText("");
    setIsGenerating(true);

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
    };
    setMessages((prev) => [...prev, tempMsg]);

    try {
      await api.sendMessage(activeChatId, fullPrompt, autoApproveEdits);
    } catch (err) {
      setIsGenerating(false);
      setErrorText(String(err));
    }
  };

  const handleRespondApproval = async (
    approvalId: string,
    approved: boolean
  ) => {
    setPendingApprovals((prev) =>
      prev.filter((r) => r.approvalId !== approvalId)
    );
    await api.respondToolApproval(approvalId, approved);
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

      <div className="flex min-h-0 flex-1 overflow-hidden">
        <Sidebar
          open={sidebarOpen}
          chats={chats}
          activeChatId={activeChatId}
          activeChatWorkspace={activeChat?.workspacePath ?? null}
          mcpStatuses={mcpStatuses}
          theme={settings.theme}
          onNewChat={handleNewChat}
          onSelectChat={handleSelectChat}
          onDeleteChat={handleDeleteChat}
          onPickWorkspace={handlePickWorkspace}
          onToggleTheme={handleToggleTheme}
          onOpenSettings={handleOpenSettings}
        />

        <ChatView
          messages={messages}
          streamingText={streamingText}
          isGenerating={isGenerating}
          pendingApprovals={pendingApprovals}
          errorText={errorText}
          activeProfile={activeProfile}
          workspacePath={activeChat?.workspacePath ?? null}
          onSendMessage={handleSendMessage}
          onCancel={() => void api.cancelGeneration()}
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
