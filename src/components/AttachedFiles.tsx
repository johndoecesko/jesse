import React, { useState } from "react";
import { FileText } from "lucide-react";
import type { AttachedFile } from "../types";

/** Вложения отправленного сообщения. Нажатие показывает содержимое файла. */
export const AttachedFiles: React.FC<{ files: AttachedFile[] }> = ({ files }) => {
  const [open, setOpen] = useState<number | null>(null);
  if (files.length === 0) return null;
  return (
    <div className="mt-2 first:mt-0">
      <div className="flex flex-wrap gap-1.5">
        {files.map((file, index) => (
          <button
            key={index}
            type="button"
            title={file.path}
            aria-expanded={open === index}
            onClick={() => setOpen(open === index ? null : index)}
            className={`inline-flex max-w-full items-center gap-1.5 rounded-[4px] border bg-[var(--bg-elevated)] px-2 py-0.5 text-xs text-[var(--text-primary)] hover:border-[var(--text-muted)] ${
              open === index ? "border-[var(--text-muted)]" : "border-[var(--border-strong)]"
            }`}
          >
            <FileText className="h-3.5 w-3.5 shrink-0 text-[var(--text-secondary)]" />
            <span className="truncate font-mono text-[12px]">{file.name}</span>
            <span className="shrink-0 text-[var(--text-secondary)]">
              {file.content.split("\n").length} стр.
            </span>
          </button>
        ))}
      </div>
      {open !== null && (
        <pre className="mt-2 max-h-72 overflow-auto rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-terminal)] p-3 text-[12px] whitespace-pre-wrap text-[var(--text-secondary)]">
          {files[open].content}
        </pre>
      )}
    </div>
  );
};
