import React, { useEffect, useState } from "react";
import type { ToolCallEvent } from "../types";

export const THINKING = "Думает…";

/** Описывает вызов инструмента словами. */
export function describeToolCall({ name, arguments: raw }: ToolCallEvent): string {
  let args: Record<string, unknown> = {};
  try {
    args = JSON.parse(raw) ?? {};
  } catch {
    // Модель прислала неполные аргументы. Название действия всё равно известно.
  }
  const text = (key: string) => (typeof args[key] === "string" ? ` ${args[key]}` : "");
  switch (name) {
    case "read_file":
      return `Читает${text("path") || " файл"}`;
    case "list_dir":
      return `Просматривает папку${text("path")}`;
    case "search_files":
      return `Ищет в проекте${text("query")}`;
    case "write_file":
      return `Записывает${text("path") || " файл"}`;
    case "edit_file":
      return `Правит${text("path") || " файл"}`;
    case "run_terminal":
      return `Выполняет команду${text("command")}`;
    default:
      return `Вызывает ${name.replace(/^mcp__/, "").replace("__", ": ")}`;
  }
}

/** Показывает текущее действие Jesse и сколько оно длится. */
export const ActivityStatus: React.FC<{ label: string }> = ({ label }) => {
  const [seconds, setSeconds] = useState(0);
  useEffect(() => {
    const start = Date.now();
    setSeconds(0);
    const timer = setInterval(() => setSeconds(Math.floor((Date.now() - start) / 1000)), 1000);
    return () => clearInterval(timer);
  }, [label]);
  return (
    <div className="flex items-center gap-2 py-1 text-[13px] text-[var(--text-secondary)]">
      <span className="h-2 w-2 shrink-0 animate-pulse rounded-full bg-[var(--accent)]" />
      <span role="status" className="truncate">
        {label}
      </span>
      {seconds >= 3 && <span className="shrink-0 tabular-nums">{seconds} с</span>}
    </div>
  );
};
