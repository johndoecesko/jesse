import React from "react";
import { AlertCircle } from "lucide-react";
import type { ErrorView } from "../types";

const button =
  "rounded-[6px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-3 py-1 text-xs font-medium text-[var(--text-primary)] hover:border-[var(--text-muted)]";

export const ErrorCard: React.FC<{
  error: ErrorView;
  onRetry: () => void;
  onChangeModel: () => void;
}> = ({ error, onRetry, onChangeModel }) => (
  <div
    role="alert"
    className="flex items-start gap-2.5 rounded-[8px] border border-[var(--danger)]/40 bg-[var(--danger-bg)] p-3.5 text-[13px]"
  >
    <AlertCircle className="mt-0.5 h-4 w-4 shrink-0 text-[var(--danger)]" />
    <div className="min-w-0 flex-1 break-words">
      <div className="font-semibold text-[var(--text-primary)]">{error.title}</div>
      {error.hint && <div className="text-[var(--text-primary)]">{error.hint}</div>}
      <div className="mt-2.5 flex flex-wrap gap-2">
        <button type="button" onClick={onRetry} className={button}>
          Повторить
        </button>
        <button type="button" onClick={onChangeModel} className={button}>
          Сменить модель
        </button>
      </div>
      {error.details && (
        <details className="mt-2.5 text-xs text-[var(--text-primary)]">
          <summary className="cursor-pointer">Подробности</summary>
          <pre className="mt-1.5 max-h-48 overflow-auto text-[12px] whitespace-pre-wrap">
            {error.details}
          </pre>
        </details>
      )}
    </div>
  </div>
);
