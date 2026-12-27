import type { AttachedFile } from "./types";

const HEADER = /(?:^|\n\n)--- Файл: (.+) ---\n```\n/;

/** Добавляет файлы к тексту запроса. В таком виде сообщение получает модель. */
export function joinAttachments(text: string, files: AttachedFile[]): string {
  const blocks = files.map((f) => `--- Файл: ${f.path} ---\n\`\`\`\n${f.content}\n\`\`\``);
  return [text, ...blocks].filter(Boolean).join("\n\n");
}

/** Отделяет вложенные файлы от текста, чтобы показать их плашками. */
export function splitAttachments(message: string): { text: string; files: AttachedFile[] } {
  const first = HEADER.exec(message);
  if (!first || !message.endsWith("\n```")) return { text: message, files: [] };
  const files = message
    .slice(first.index)
    .split(/(?:^|\n```)(?:\n\n)?(?=--- Файл: .+ ---\n```\n)/)
    .filter(Boolean)
    .map((block) => {
      const [, path] = /^--- Файл: (.+) ---\n/.exec(block)!;
      const content = block.slice(block.indexOf("\n```\n") + 5).replace(/\n```$/, "");
      return { path, name: path.split(/[/\\]/).pop() ?? path, content };
    });
  return { text: message.slice(0, first.index), files };
}
