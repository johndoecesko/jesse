import React, { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Copy, Minus, PanelLeft, Square, X } from "lucide-react";
import type { ModelProfile } from "../types";
import { JesseLogo } from "./JesseLogo";

interface TitlebarProps {
  profiles: ModelProfile[];
  sidebarOpen: boolean;
  autoApproveEdits: boolean;
  onToggleSidebar: () => void;
  onSelectProfile: (id: string) => void;
  onToggleAutoApproveEdits: () => void;
  onOpenSettings: () => void;
}

export const Titlebar: React.FC<TitlebarProps> = ({
  profiles,
  sidebarOpen,
  autoApproveEdits,
  onToggleSidebar,
  onSelectProfile,
  onToggleAutoApproveEdits,
  onOpenSettings,
}) => {
  const [isMaximized, setIsMaximized] = useState(false);
  const activeProfile = profiles.find((p) => p.isActive) ?? null;

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    const win = getCurrentWindow();
    win.isMaximized().then(setIsMaximized).catch(() => {});
    win
      .onResized(() => {
        win.isMaximized().then(setIsMaximized).catch(() => {});
      })
      .then((fn) => {
        unlisten = fn;
      })
      .catch(() => {});
    return () => {
      if (unlisten) unlisten();
    };
  }, []);

  const handleMinimize = () => {
    void getCurrentWindow().minimize();
  };

  const handleMaximize = () => {
    void getCurrentWindow().toggleMaximize();
  };

  const handleClose = () => {
    void getCurrentWindow().close();
  };

  return (
    <header
      data-tauri-drag-region
      className="flex h-10 shrink-0 select-none items-center justify-between border-b border-[var(--border-subtle)] bg-[var(--bg-surface)] pl-3"
    >
      {/* Left: Logo + Sidebar toggle + Profile selector */}
      <div className="flex items-center gap-2.5">
        <div
          data-tauri-drag-region
          className="flex items-center gap-2 pr-1"
        >
          <JesseLogo size={20} />
          <span className="text-[13px] font-semibold tracking-tight text-[var(--text-primary)]">
            Jesse
          </span>
        </div>

        <button
          type="button"
          onClick={onToggleSidebar}
          title={
            sidebarOpen
              ? "Свернуть сайдбар (Ctrl+B)"
              : "Развернуть сайдбар (Ctrl+B)"
          }
          className="flex h-7 w-7 items-center justify-center rounded-[6px] text-[var(--text-secondary)] hover:bg-[var(--bg-elevated)] hover:text-[var(--text-primary)]"
        >
          <PanelLeft className="h-4 w-4" />
        </button>

        <div className="h-4 w-px bg-[var(--border-subtle)]" />

        {/* Profile / Model quick selector */}
        {profiles.length > 0 ? (
          <div className="relative flex items-center gap-2 rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-canvas)] px-2.5 py-1">
            <span
              className="h-2 w-2 shrink-0 rounded-full bg-[var(--accent)]"
              title="Активный профиль"
            />
            <select
              value={activeProfile?.id ?? ""}
              onChange={(e) => {
                if (e.target.value) onSelectProfile(e.target.value);
              }}
              className="max-w-[260px] cursor-pointer bg-transparent pr-1 text-xs font-medium text-[var(--text-primary)] outline-none"
            >
              {profiles.map((p) => (
                <option
                  key={p.id}
                  value={p.id}
                  className="bg-[var(--bg-surface)] text-[var(--text-primary)]"
                >
                  {p.name} · {p.model}
                </option>
              ))}
            </select>
          </div>
        ) : (
          <button
            type="button"
            onClick={onOpenSettings}
            className="flex items-center gap-1.5 rounded-[6px] border border-[var(--accent-border)] bg-[var(--accent-muted)] px-2.5 py-1 text-xs font-medium text-[var(--accent)] hover:opacity-90"
          >
            <span className="h-1.5 w-1.5 rounded-full bg-[var(--accent)]" />
            <span>Подключить модель</span>
          </button>
        )}
      </div>

      {/* Middle drag region */}
      <div data-tauri-drag-region className="h-full flex-1" />

      {/* Right: Auto-edit toggle + Windows window controls */}
      <div className="flex h-full items-center">
        <button
          type="button"
          onClick={onToggleAutoApproveEdits}
          title="Автоматически применять правки файлов в этой сессии без подтверждения"
          className={`mr-3 flex items-center gap-2 rounded-[6px] border px-2.5 py-1 text-xs font-medium ${
            autoApproveEdits
              ? "border-[var(--accent-border)] bg-[var(--accent-muted)] text-[var(--accent)]"
              : "border-[var(--border-subtle)] bg-[var(--bg-canvas)] text-[var(--text-secondary)] hover:border-[var(--border-strong)] hover:text-[var(--text-primary)]"
          }`}
        >
          <span
            className={`inline-block h-2 w-2 rounded-full ${
              autoApproveEdits ? "bg-[var(--accent)]" : "bg-[var(--text-muted)]"
            }`}
          />
          <span>Автоправка</span>
        </button>

        {/* Native-style Windows 11 caption buttons */}
        <button
          type="button"
          onClick={handleMinimize}
          title="Свернуть"
          className="flex h-full w-11 items-center justify-center text-[var(--text-secondary)] hover:bg-[var(--bg-elevated)] hover:text-[var(--text-primary)]"
        >
          <Minus className="h-3.5 w-3.5" />
        </button>
        <button
          type="button"
          onClick={handleMaximize}
          title={isMaximized ? "Восстановить" : "Развернуть"}
          className="flex h-full w-11 items-center justify-center text-[var(--text-secondary)] hover:bg-[var(--bg-elevated)] hover:text-[var(--text-primary)]"
        >
          {isMaximized ? (
            <Copy className="h-3 w-3" />
          ) : (
            <Square className="h-3 w-3" />
          )}
        </button>
        <button
          type="button"
          onClick={handleClose}
          title="Закрыть"
          className="flex h-full w-11 items-center justify-center text-[var(--text-secondary)] hover:bg-[#E81123] hover:text-white"
        >
          <X className="h-4 w-4" />
        </button>
      </div>
    </header>
  );
};
