import React, { useMemo, useState } from "react";
import {
  FolderOpen,
  MessageSquare,
  Moon,
  Plus,
  Search,
  Settings,
  Sun,
  Trash2,
} from "lucide-react";
import type { ChatSummary, McpServerStatus } from "../types";

interface SidebarProps {
  open: boolean;
  chats: ChatSummary[];
  activeChatId: string | null;
  activeChatWorkspace: string | null;
  mcpStatuses: McpServerStatus[];
  theme: "light" | "dark";
  onNewChat: () => void;
  sessions: Record<string, { isGenerating: boolean; pendingApprovals: unknown[] }>;
  onSelectChat: (id: string) => void;
  onDeleteChat: (id: string) => void;
  /** Сколько чатов ещё можно вернуть. */
  deletedCount: number;
  onRestoreChats: () => void;
  onPickWorkspace: () => void;
  onToggleTheme: () => void;
  onOpenSettings: (tab?: "profiles" | "mcp" | "general") => void;
}

function shortenPath(path: string): string {
  const parts = path.split(/[/\\]+/).filter(Boolean);
  if (parts.length <= 2) return path;
  return `${parts[0]}\\...\\${parts[parts.length - 1]}`;
}

function groupChatsByDate(chats: ChatSummary[]): Array<{
  label: string;
  items: ChatSummary[];
}> {
  const now = new Date();
  const startToday = new Date(
    now.getFullYear(),
    now.getMonth(),
    now.getDate()
  ).getTime();
  const startYesterday = startToday - 86_400_000;

  const today: ChatSummary[] = [];
  const yesterday: ChatSummary[] = [];
  const earlier: ChatSummary[] = [];

  for (const chat of chats) {
    const ts = new Date(chat.updatedAt).getTime();
    if (ts >= startToday) {
      today.push(chat);
    } else if (ts >= startYesterday) {
      yesterday.push(chat);
    } else {
      earlier.push(chat);
    }
  }

  const groups: Array<{ label: string; items: ChatSummary[] }> = [];
  if (today.length > 0) groups.push({ label: "Сегодня", items: today });
  if (yesterday.length > 0) groups.push({ label: "Вчера", items: yesterday });
  if (earlier.length > 0) groups.push({ label: "Ранее", items: earlier });
  return groups;
}

export const Sidebar: React.FC<SidebarProps> = ({
  open,
  chats,
  activeChatId,
  activeChatWorkspace,
  mcpStatuses,
  theme,
  onNewChat,
  sessions,
  onSelectChat,
  onDeleteChat,
  deletedCount,
  onRestoreChats,
  onPickWorkspace,
  onToggleTheme,
  onOpenSettings,
}) => {
  const [search, setSearch] = useState("");

  const groupedChats = useMemo(() => {
    const q = search.trim().toLowerCase();
    const filtered = q
      ? chats.filter((c) => c.title.toLowerCase().includes(q))
      : chats;
    return groupChatsByDate(filtered);
  }, [chats, search]);

  if (!open) return null;

  const connectedMcp = mcpStatuses.filter((s) => s.connected).length;
  const hasMcpError = mcpStatuses.some((s) => !s.connected);
  const mcpDotColor =
    mcpStatuses.length === 0
      ? "bg-[var(--text-muted)]"
      : hasMcpError
        ? "bg-[var(--danger)]"
        : "bg-[var(--success)]";

  return (
    <aside className="flex h-full w-[260px] shrink-0 flex-col border-r border-[var(--border-subtle)] bg-[var(--bg-surface)]">
      {/* Top: + Новый чат + Search */}
      <div className="space-y-2 border-b border-[var(--border-subtle)] p-3">
        <button
          type="button"
          onClick={onNewChat}
          className="flex w-full items-center justify-center gap-1.5 rounded-[6px] bg-[var(--accent)] px-3 py-2 text-[13px] font-medium text-[var(--accent-foreground)] hover:bg-[var(--accent-hover)]"
        >
          <Plus className="h-4 w-4" />
          <span>Новый чат</span>
        </button>

        <div className="relative">
          <Search className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 text-[var(--text-muted)]" />
          <input
            type="text"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder="Поиск по чатам..."
            className="w-full rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-canvas)] py-1.5 pr-2.5 pl-8 text-xs text-[var(--text-primary)] placeholder:text-[var(--text-muted)] outline-none focus:border-[var(--accent)]"
          />
        </div>
      </div>

      {/* Center: Grouped chats */}
      <div className="flex-1 overflow-y-auto px-2 py-2.5">
        {groupedChats.length === 0 ? (
          <p className="px-2 py-4 text-xs text-[var(--text-muted)]">
            {search.trim() ? "Ничего не найдено" : "Нет сохранённых чатов"}
          </p>
        ) : (
          <div className="space-y-4">
            {groupedChats.map((group) => (
              <div key={group.label}>
                <div className="mb-1 px-2 text-[11px] font-semibold uppercase tracking-[0.06em] text-[var(--text-muted)]">
                  {group.label}
                </div>
                <div className="space-y-0.5">
                  {group.items.map((chat) => {
                    const isSelected = chat.id === activeChatId;
                    return (
                      <div
                        key={chat.id}
                        className={`group flex items-center justify-between rounded-[6px] border-l-2 px-2.5 py-1.5 text-[13px] ${
                          isSelected
                            ? "border-l-[var(--accent)] bg-[var(--bg-elevated)] font-medium text-[var(--text-primary)]"
                            : "border-l-transparent text-[var(--text-secondary)] hover:bg-[var(--bg-elevated)] hover:text-[var(--text-primary)]"
                        }`}
                      >
                        <button
                          type="button"
                          onClick={() => onSelectChat(chat.id)}
                          className="flex min-w-0 flex-1 items-center gap-2 text-left"
                        >
                          {sessions[chat.id]?.pendingApprovals.length ? (
                            <span className="text-[var(--accent)]" title="Ожидает подтверждения">◆</span>
                          ) : sessions[chat.id]?.isGenerating ? (
                            <span className="animate-pulse text-[var(--accent)]" title="Выполняется">●</span>
                          ) : <MessageSquare className="h-3.5 w-3.5 shrink-0 opacity-70" />}
                          <span className="truncate">{chat.title}</span>
                        </button>
                        <button
                          type="button"
                          onClick={() => onDeleteChat(chat.id)}
                          disabled={sessions[chat.id]?.isGenerating}
                          title={sessions[chat.id]?.isGenerating ? "Сначала остановите генерацию" : "Удалить чат"}
                          className="ml-1 rounded-[4px] p-1 text-[var(--text-muted)] opacity-0 hover:bg-[var(--danger-bg)] hover:text-[var(--danger)] group-hover:opacity-100 focus-visible:opacity-100"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                        </button>
                      </div>
                    );
                  })}
                </div>
              </div>
            ))}
          </div>
        )}
      </div>

      {deletedCount > 0 && (
        <div
          role="status"
          className="mx-3 mb-2 flex items-center justify-between gap-2 rounded-[6px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-2.5 py-1.5 text-xs"
        >
          <span>{deletedCount === 1 ? "Чат удалён" : `Удалено чатов: ${deletedCount}`}</span>
          <button
            type="button"
            onClick={onRestoreChats}
            className="font-medium text-[var(--accent)] hover:underline"
          >
            Вернуть
          </button>
        </div>
      )}

      {/* Bottom pinned footer */}
      <div className="space-y-2 border-t border-[var(--border-subtle)] p-3">
        {/* 1. Workspace pill */}
        <button
          type="button"
          onClick={onPickWorkspace}
          title={activeChatWorkspace ?? "Выбрать рабочую папку (Workspace)"}
          className="flex w-full items-center gap-2 rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-canvas)] px-2.5 py-1.5 text-left text-xs text-[var(--text-secondary)] hover:border-[var(--border-strong)] hover:text-[var(--text-primary)]"
        >
          <FolderOpen className="h-3.5 w-3.5 shrink-0 text-[var(--accent)]" />
          <span className="truncate font-mono text-[12px]">
            {activeChatWorkspace
              ? shortenPath(activeChatWorkspace)
              : "Выбрать Workspace"}
          </span>
        </button>

        {/* 2. MCP Status */}
        <button
          type="button"
          onClick={() => onOpenSettings("mcp")}
          className="flex w-full items-center justify-between rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-canvas)] px-2.5 py-1.5 text-xs text-[var(--text-secondary)] hover:border-[var(--border-strong)] hover:text-[var(--text-primary)]"
        >
          <span className="flex items-center gap-2">
            <span className={`h-2 w-2 rounded-full ${mcpDotColor}`} />
            <span>MCP: {connectedMcp} активны</span>
          </span>
          {hasMcpError && (
            <span className="text-[11px] text-[var(--danger)]">ошибка</span>
          )}
        </button>

        {/* 3. Settings & Theme toggle */}
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => onOpenSettings("profiles")}
            className="flex flex-1 items-center justify-center gap-2 rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] px-3 py-1.5 text-xs font-medium text-[var(--text-primary)] hover:border-[var(--border-strong)]"
          >
            <Settings className="h-3.5 w-3.5" />
            <span>Настройки</span>
          </button>
          <button
            type="button"
            onClick={onToggleTheme}
            title={
              theme === "dark"
                ? "Переключить на светлую тему"
                : "Переключить на тёмную тему"
            }
            className="flex h-8 w-8 items-center justify-center rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] text-[var(--text-secondary)] hover:border-[var(--border-strong)] hover:text-[var(--text-primary)]"
          >
            {theme === "dark" ? (
              <Sun className="h-3.5 w-3.5" />
            ) : (
              <Moon className="h-3.5 w-3.5" />
            )}
          </button>
        </div>
      </div>
    </aside>
  );
};
