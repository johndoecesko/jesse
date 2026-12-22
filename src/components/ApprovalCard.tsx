import React from "react";
import { FileEdit, Folder, Plug, ShieldAlert, Terminal } from "lucide-react";
import type { ApprovalRequest } from "../types";
import { computeDiffStats, DiffPreview } from "./DiffPreview";

interface ApprovalCardProps {
  request: ApprovalRequest;
  onRespond: (approvalId: string, approved: boolean) => void;
}

export const ApprovalCard: React.FC<ApprovalCardProps> = ({
  request,
  onRespond,
}) => {
  let parsedArgs: Record<string, unknown> = {};
  try {
    parsedArgs = JSON.parse(request.arguments) as Record<string, unknown>;
  } catch {
    parsedArgs = {};
  }

  const isFileEdit =
    request.toolName === "write_file" || request.toolName === "edit_file";
  const isTerminal = request.toolName === "run_terminal";
  const isMcp = request.toolName.startsWith("mcp__");

  const filePath = typeof parsedArgs.path === "string" ? parsedArgs.path : "";
  const stats =
    isFileEdit && request.oldContent !== null && request.newContent !== null
      ? computeDiffStats(request.oldContent, request.newContent)
      : null;

  const approveLabel = isFileEdit
    ? "Применить"
    : isTerminal
      ? "Выполнить"
      : "Разрешить";

  return (
    <div className="my-3 overflow-hidden rounded-[8px] border border-[var(--accent-border)] bg-[var(--bg-surface)]">
      {/* Header */}
      <div className="flex items-center justify-between gap-2 border-b border-[var(--border-subtle)] px-3.5 py-2.5 text-xs">
        <div className="flex min-w-0 items-center gap-2">
          {isFileEdit ? (
            <FileEdit className="h-4 w-4 shrink-0 text-[var(--accent)]" />
          ) : isTerminal ? (
            <Terminal className="h-4 w-4 shrink-0 text-[var(--accent)]" />
          ) : isMcp ? (
            <Plug className="h-4 w-4 shrink-0 text-[var(--accent)]" />
          ) : (
            <ShieldAlert className="h-4 w-4 shrink-0 text-[var(--accent)]" />
          )}

          {isFileEdit && filePath ? (
            <span className="truncate font-mono text-[13px] font-medium text-[var(--text-primary)]">
              {filePath}
            </span>
          ) : isTerminal ? (
            <span className="flex items-center gap-1.5 truncate text-[var(--text-secondary)]">
              <Folder className="h-3.5 w-3.5 shrink-0" />
              <span className="truncate font-mono text-[12px]">
                {request.cwd ?? "Workspace"}
              </span>
            </span>
          ) : (
            <span className="font-mono text-[13px] font-medium text-[var(--text-primary)]">
              {request.toolName}
            </span>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-2">
          {stats && (
            <span className="rounded-[4px] border border-[var(--border-subtle)] bg-[var(--bg-terminal)] px-2 py-0.5 font-mono text-[11px]">
              <span className="text-[var(--success)]">+{stats.added}</span>
              <span className="mx-1 text-[var(--text-muted)]">/</span>
              <span className="text-[var(--danger)]">-{stats.removed}</span>
            </span>
          )}
          <span className="rounded-[4px] bg-[var(--accent-muted)] px-2 py-0.5 text-[11px] font-medium text-[var(--accent)]">
            Ждёт подтверждения
          </span>
        </div>
      </div>

      {/* Body */}
      {isFileEdit &&
      request.oldContent !== null &&
      request.newContent !== null ? (
        <DiffPreview
          oldContent={request.oldContent}
          newContent={request.newContent}
        />
      ) : isTerminal ? (
        <div className="bg-[var(--bg-terminal)] px-3.5 py-3 font-mono text-[13px] text-[var(--accent)]">
          $ {request.command ?? String(parsedArgs.command ?? "")}
        </div>
      ) : (
        <pre className="max-h-48 overflow-auto bg-[var(--bg-terminal)] p-3.5 font-mono text-[13px] text-[var(--text-primary)]">
          {JSON.stringify(parsedArgs, null, 2)}
        </pre>
      )}

      {/* Footer */}
      <div className="flex items-center justify-end gap-2 border-t border-[var(--border-subtle)] bg-[var(--bg-surface)] px-3.5 py-2.5">
        <button
          type="button"
          onClick={() => onRespond(request.approvalId, false)}
          className="rounded-[6px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-3 py-1.5 text-xs font-medium text-[var(--text-primary)] hover:border-[var(--text-secondary)]"
        >
          Отклонить
        </button>
        <button
          type="button"
          onClick={() => onRespond(request.approvalId, true)}
          className="rounded-[6px] bg-[var(--accent)] px-3.5 py-1.5 text-xs font-medium text-[var(--accent-foreground)] hover:bg-[var(--accent-hover)]"
        >
          {approveLabel}
        </button>
      </div>
    </div>
  );
};
