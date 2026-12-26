import React, { useEffect, useState } from "react";
import { ScrollText } from "lucide-react";
import { api } from "../api";
import type { ProjectRules } from "../types";

/** Показывает, какой файл правил Jesse добавляет к запросам в этой папке. */
export const RulesBadge: React.FC<{
  workspacePath: string | null;
  refreshKey: unknown;
}> = ({ workspacePath, refreshKey }) => {
  const [rules, setRules] = useState<ProjectRules | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let stale = false;
    const load = async () => {
      try {
        const next = workspacePath ? await api.getProjectRules(workspacePath) : null;
        if (stale) return;
        setRules(next);
        setError(null);
      } catch (err) {
        if (stale) return;
        setRules(null);
        setError(String(err));
      }
    };
    void load();
    // Файл могли изменить в другом редакторе.
    window.addEventListener("focus", load);
    return () => {
      stale = true;
      window.removeEventListener("focus", load);
    };
  }, [workspacePath, refreshKey]);

  if (!rules && !error) return null;
  const title = error
    ? error
    : `Правила добавляются к каждому запросу в этой папке.${
        rules?.truncated ? " Файл большой, используется только начало (16 КБ)." : ""
      }`;
  return (
    <span
      title={title}
      className={`inline-flex min-w-0 items-center gap-1.5 px-2 py-1 text-xs ${
        error ? "text-[var(--danger)]" : "text-[var(--text-secondary)]"
      }`}
    >
      <ScrollText className="h-3.5 w-3.5 shrink-0" />
      <span className="truncate">
        {error ? "Правила не прочитаны" : `Правила: ${rules?.name}`}
        {rules?.truncated && " (часть)"}
      </span>
    </span>
  );
};
