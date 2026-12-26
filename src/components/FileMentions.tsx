import React, { useEffect, useRef, useState } from "react";
import { FileText } from "lucide-react";
import { api } from "../api";

const LIST_ID = "file-mentions";
const optionId = (index: number) => `${LIST_ID}-${index}`;

interface Options {
  input: string;
  setInput: (value: string) => void;
  textareaRef: React.RefObject<HTMLTextAreaElement | null>;
  workspacePath: string | null;
  onPick: (path: string) => void;
}

/** Подсказка файлов для слова после @. Поиск и ранжирование выполняет Rust. */
export function useFileMentions({ input, setInput, textareaRef, workspacePath, onPick }: Options) {
  const [caret, setCaret] = useState<number | null>(null);
  const [dismissed, setDismissed] = useState<number | null>(null);
  const [found, setFound] = useState<{ key: string; files: string[] } | null>(null);
  const [active, setActive] = useState(0);

  const match = caret === null ? null : /(?:^|[\s(])@([^\s@]*)$/.exec(input.slice(0, caret));
  const query = match?.[1] ?? "";
  const start = match && caret !== null ? caret - query.length - 1 : null;
  const isOpen = workspacePath !== null && start !== null && start !== dismissed;
  const key = isOpen ? JSON.stringify([workspacePath, query]) : null;
  // Старые результаты не выбираем: они относятся к другому запросу.
  const files = found && found.key === key ? found.files : null;

  useEffect(() => {
    if (key === null || workspacePath === null) return;
    let stale = false;
    const timer = setTimeout(async () => {
      const result = await api.suggestFiles(workspacePath, query).catch(() => []);
      if (stale) return;
      setFound({ key, files: result });
      setActive(0);
    }, 80);
    return () => {
      stale = true;
      clearTimeout(timer);
    };
  }, [key, workspacePath, query]);

  // Закрытая через Esc подсказка появится снова у следующего @.
  useEffect(() => {
    if (start === null) setDismissed(null);
  }, [start]);

  const pick = (path: string) => {
    if (start === null || caret === null) return;
    const rest = input.slice(caret);
    const inserted = `@${path}${/^\s/.test(rest) ? "" : " "}`;
    const position = start + inserted.length;
    setInput(input.slice(0, start) + inserted + rest);
    setCaret(null);
    onPick(path);
    requestAnimationFrame(() => {
      textareaRef.current?.focus();
      textareaRef.current?.setSelectionRange(position, position);
    });
  };

  /** Возвращает true, если клавиша обработана подсказкой. */
  const handleKeyDown = (e: React.KeyboardEvent): boolean => {
    if (!isOpen || e.nativeEvent.isComposing) return false;
    if (e.key === "Escape") {
      setDismissed(start);
    } else if (e.key === "Tab" || (e.key === "Enter" && !e.shiftKey)) {
      if (files?.length === 0) return false;
      if (files) pick(files[active]);
    } else if ((e.key === "ArrowDown" || e.key === "ArrowUp") && files?.length) {
      const step = e.key === "ArrowDown" ? 1 : files.length - 1;
      setActive((active + step) % files.length);
    } else {
      return false;
    }
    e.preventDefault();
    return true;
  };

  const expanded = isOpen && files !== null && files.length > 0;
  return {
    isOpen,
    files,
    active,
    setActive,
    pick,
    handleKeyDown,
    close: () => setCaret(null),
    trackCaret: (e: React.SyntheticEvent<HTMLTextAreaElement>) => {
      const { selectionStart, selectionEnd } = e.currentTarget;
      setCaret(selectionStart === selectionEnd ? selectionStart : null);
    },
    inputProps: {
      "aria-autocomplete": "list" as const,
      "aria-controls": expanded ? LIST_ID : undefined,
      "aria-activedescendant": expanded ? optionId(active) : undefined,
    },
  };
}

export const FileMentions: React.FC<{ mentions: ReturnType<typeof useFileMentions> }> = ({
  mentions: { isOpen, files, active, setActive, pick },
}) => {
  const activeRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    activeRef.current?.scrollIntoView({ block: "nearest" });
  }, [active, files]);

  if (!isOpen || files === null) return null;
  return (
    <div className="absolute inset-x-0 bottom-full z-10 mb-1.5 max-h-64 overflow-y-auto rounded-[8px] border border-[var(--border-strong)] bg-[var(--bg-elevated)] p-1">
      {files.length === 0 && (
        <div className="px-2.5 py-1.5 text-xs text-[var(--text-muted)]">Файлы не найдены</div>
      )}
      <div id={LIST_ID} role="listbox" aria-label="Файлы проекта">
        {files.map((path, index) => {
          const slash = path.lastIndexOf("/") + 1;
          return (
            <div
              key={path}
              id={optionId(index)}
              ref={index === active ? activeRef : undefined}
              role="option"
              aria-selected={index === active}
              title={path}
              onMouseMove={() => setActive(index)}
              onMouseDown={(e) => {
                e.preventDefault();
                pick(path);
              }}
              className={`flex cursor-pointer items-center gap-2 rounded-[6px] px-2.5 py-1.5 font-mono text-[12px] ${
                index === active ? "bg-[var(--bg-surface)]" : ""
              }`}
            >
              <FileText className="h-3.5 w-3.5 shrink-0 text-[var(--accent)]" />
              <span className="shrink-0 text-[var(--text-primary)]">{path.slice(slash)}</span>
              <span className="truncate text-[var(--text-muted)]">{path.slice(0, slash)}</span>
            </div>
          );
        })}
      </div>
    </div>
  );
};
