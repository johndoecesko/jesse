import React from "react";
import { diffLines } from "diff";

interface DiffPreviewProps {
  oldContent: string;
  newContent: string;
}

export function computeDiffStats(oldContent: string, newContent: string): {
  added: number;
  removed: number;
} {
  const parts = diffLines(oldContent, newContent);
  let added = 0;
  let removed = 0;
  for (const part of parts) {
    const count = part.value.replace(/\n$/, "").split("\n").length;
    if (part.added) added += count;
    else if (part.removed) removed += count;
  }
  return { added, removed };
}

export const DiffPreview: React.FC<DiffPreviewProps> = ({
  oldContent,
  newContent,
}) => {
  const parts = diffLines(oldContent, newContent);
  let lineNum = 1;

  return (
    <div className="max-h-72 overflow-auto bg-[var(--bg-terminal)] font-mono text-[13px] leading-5">
      {parts.map((part, idx) => {
        const lines = part.value.replace(/\n$/, "").split("\n");
        const bgClass = part.added
          ? "bg-[var(--success-bg)] text-[var(--success)]"
          : part.removed
            ? "bg-[var(--danger-bg)] text-[var(--danger)]"
            : "text-[var(--text-secondary)]";
        const prefix = part.added ? "+" : part.removed ? "-" : " ";

        return lines.map((line, lineIdx) => {
          const displayNum = part.removed ? " " : String(lineNum++);
          return (
            <div
              key={`${idx}-${lineIdx}`}
              className={`flex whitespace-pre-wrap px-3 py-0.5 ${bgClass}`}
            >
              <span className="mr-3 w-8 shrink-0 select-none text-right text-[11px] text-[var(--text-muted)]">
                {displayNum}
              </span>
              <span className="mr-2 w-3 shrink-0 select-none opacity-80">
                {prefix}
              </span>
              <span className="break-all">{line}</span>
            </div>
          );
        });
      })}
    </div>
  );
};
