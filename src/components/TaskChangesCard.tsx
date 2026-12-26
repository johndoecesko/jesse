import React, { useState } from "react";
import { ChevronDown, ChevronRight, Undo2 } from "lucide-react";
import { api } from "../api";
import type { FileDiff, TaskChanges, UndoResult } from "../types";
import { DiffPreview } from "./DiffPreview";

const FileRow: React.FC<{ taskId: string; file: TaskChanges["files"][number] }> = ({
  taskId,
  file,
}) => {
  const [open, setOpen] = useState(false);
  const [diff, setDiff] = useState<FileDiff | null>(null);
  const [error, setError] = useState<string | null>(null);

  const toggle = async () => {
    setOpen(!open);
    if (open) return;
    try {
      setDiff(await api.getTaskDiff(taskId, file.path));
      setError(null);
    } catch (err) {
      setError(String(err));
    }
  };

  const Chevron = open ? ChevronDown : ChevronRight;
  return (
    <div className="border-t border-[var(--border-subtle)]">
      <button
        type="button"
        aria-expanded={open}
        onClick={toggle}
        className="flex w-full items-center gap-2 px-3 py-1.5 text-left text-xs hover:bg-[var(--bg-elevated)]"
      >
        <Chevron className="h-3.5 w-3.5 shrink-0 text-[var(--text-muted)]" />
        <span
          className={`truncate font-mono text-[12px] ${
            file.reverted
              ? "text-[var(--text-muted)] line-through"
              : "text-[var(--text-primary)]"
          }`}
        >
          {file.path}
        </span>
        <span className="ml-auto shrink-0 text-[var(--text-muted)]">
          {file.reverted ? "откачен" : file.created ? "новый" : ""}
        </span>
      </button>
      {open && error && (
        <div className="px-3 py-1.5 text-xs text-[var(--danger)]">{error}</div>
      )}
      {open && diff && <DiffPreview oldContent={diff.before} newContent={diff.after} />}
    </div>
  );
};

/** Файлы, которые Jesse изменил за одну задачу, и кнопка отката. */
export const TaskChangesCard: React.FC<{
  chatId: string;
  changes: TaskChanges;
  disabled: boolean;
  onUndone: () => Promise<void>;
}> = ({ chatId, changes, disabled, onUndone }) => {
  const [confirming, setConfirming] = useState(false);
  const [busy, setBusy] = useState(false);
  const [failed, setFailed] = useState<UndoResult[]>([]);
  const [error, setError] = useState<string | null>(null);

  const remaining = changes.files.filter((f) => !f.reverted);
  const removed = remaining.filter((f) => f.created).length;

  const undo = async () => {
    setBusy(true);
    setError(null);
    try {
      const results = await api.undoTask(chatId, changes.taskId);
      setFailed(results.filter((r) => r.error !== null));
      await onUndone();
    } catch (err) {
      setError(String(err));
    } finally {
      setBusy(false);
      setConfirming(false);
    }
  };

  const button =
    "inline-flex items-center gap-1.5 rounded-[6px] px-2 py-1 disabled:cursor-not-allowed disabled:opacity-45";
  return (
    <div className="overflow-hidden rounded-[8px] border border-[var(--border-subtle)] bg-[var(--bg-surface)] text-xs">
      <div className="flex min-h-9 flex-wrap items-center gap-2 px-3 py-1">
        <span className="font-medium text-[var(--text-primary)]">
          {remaining.length === 0
            ? "Правки откачены"
            : `Изменено файлов: ${remaining.length}`}
        </span>
        {remaining.length > 0 && (
          <div className="ml-auto flex items-center gap-1">
            {confirming ? (
              <>
                <span className="text-[var(--text-secondary)]">
                  Вернуть файлы к состоянию до задачи?
                  {removed > 0 && ` Новых файлов будет удалено: ${removed}.`}
                </span>
                <button
                  type="button"
                  autoFocus
                  disabled={busy || disabled}
                  onClick={undo}
                  className={`${button} font-medium text-[var(--danger)] hover:bg-[var(--danger-bg)]`}
                >
                  Да, откатить
                </button>
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => setConfirming(false)}
                  className={`${button} text-[var(--text-secondary)] hover:bg-[var(--bg-elevated)]`}
                >
                  Отмена
                </button>
              </>
            ) : (
              <button
                type="button"
                disabled={disabled}
                title="Ваши собственные правки сохранятся. Изменения от команд терминала и MCP не откатываются."
                onClick={() => setConfirming(true)}
                className={`${button} text-[var(--text-secondary)] hover:bg-[var(--bg-elevated)] hover:text-[var(--text-primary)]`}
              >
                <Undo2 className="h-3.5 w-3.5" />
                Откатить
              </button>
            )}
          </div>
        )}
      </div>
      {(error || failed.length > 0) && (
        <div
          role="alert"
          className="space-y-1 border-t border-[var(--border-subtle)] bg-[var(--danger-bg)] px-3 py-1.5 text-[var(--danger)]"
        >
          {error && <div>{error}</div>}
          {failed.map((f) => (
            <div key={f.path}>
              <span className="font-mono">{f.path}</span>: {f.error}
            </div>
          ))}
        </div>
      )}
      {changes.files.map((file) => (
        <FileRow key={file.path} taskId={changes.taskId} file={file} />
      ))}
    </div>
  );
};
