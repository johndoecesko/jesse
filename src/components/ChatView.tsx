import React, { Fragment, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  ArrowDown,
  ChevronDown,
  ChevronRight,
  FileText,
  Paperclip,
  Send,
  Square,
  Terminal,
  Wrench,
  X,
} from "lucide-react";
import type {
  ApprovalRequest,
  AttachedFile,
  ChatImage,
  ChatSummary,
  ErrorView,
  ModelProfile,
  StoredMessage,
  TaskChanges,
} from "../types";
import { api } from "../api";
import { splitAttachments } from "../attachments";
import { ActivityStatus } from "./ActivityStatus";
import { AttachedFiles } from "./AttachedFiles";
import { ErrorCard } from "./ErrorCard";
import { MarkdownRenderer } from "./MarkdownRenderer";
import { ApprovalCard } from "./ApprovalCard";
import { JesseLogo } from "./JesseLogo";
import { FileMentions, useFileMentions } from "./FileMentions";
import { MessageImages, imageSource, readImage } from "./MessageImages";
import { RulesBadge } from "./RulesBadge";
import { TaskChangesCard } from "./TaskChangesCard";

interface ChatViewProps {
  chat: ChatSummary | null;
  messages: StoredMessage[];
  streamingText: string;
  isGenerating: boolean;
  pendingApprovals: ApprovalRequest[];
  activity: string;
  error: ErrorView | null;
  activeProfile: ModelProfile | null;
  workspacePath: string | null;
  onSendMessage: (
    text: string,
    attachments: AttachedFile[],
    images?: ChatImage[]
  ) => void;
  onRetry: () => void;
  onCancel: () => void;
  onRespondApproval: (approvalId: string, approved: boolean) => void;
  onOpenSettings: (tab?: "profiles" | "mcp" | "general") => void;
}

function summarizeQuietTool(
  toolName: string,
  content: string,
  prevToolCallsJson?: string | null,
  toolCallId?: string | null
): string {
  let pathHint = "";
  if (prevToolCallsJson && toolCallId) {
    try {
      const calls = JSON.parse(prevToolCallsJson) as Array<{
        id: string;
        arguments: string;
      }>;
      const match = calls.find((c) => c.id === toolCallId);
      if (match) {
        const args = JSON.parse(match.arguments) as Record<string, unknown>;
        if (typeof args.path === "string") pathHint = args.path;
        else if (typeof args.query === "string") pathHint = `"${args.query}"`;
      }
    } catch {
      // ignore parse errors
    }
  }

  const linesCount = content ? content.split("\n").length : 0;
  switch (toolName) {
    case "read_file":
      return `Прочитан ${pathHint || "файл"} · ${linesCount} строк`;
    case "list_dir":
      return `Просмотрена папка ${pathHint || "."} · ${linesCount} записей`;
    case "search_files":
      return `Поиск ${pathHint || ""} · ${linesCount} совпадений`;
    default:
      return `${toolName}`;
  }
}

const QuietToolPill: React.FC<{
  msg: StoredMessage;
  prevToolCallsJson?: string | null;
}> = ({ msg, prevToolCallsJson }) => {
  const [expanded, setExpanded] = useState(false);
  const label = summarizeQuietTool(
    msg.toolName ?? "tool",
    msg.content,
    prevToolCallsJson,
    msg.toolCallId
  );

  return (
    <div className="my-1.5">
      <button
        type="button"
        onClick={() => setExpanded((v) => !v)}
        className="flex h-8 w-full items-center justify-between rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-surface)] px-3 text-left text-xs text-[var(--text-secondary)] hover:border-[var(--border-strong)] hover:text-[var(--text-primary)]"
      >
        <span className="flex min-w-0 items-center gap-2">
          {expanded ? (
            <ChevronDown className="h-3.5 w-3.5 shrink-0 text-[var(--text-muted)]" />
          ) : (
            <ChevronRight className="h-3.5 w-3.5 shrink-0 text-[var(--text-muted)]" />
          )}
          <FileText className="h-3.5 w-3.5 shrink-0 text-[var(--accent)]" />
          <span className="truncate font-mono text-[12px]">{label}</span>
        </span>
      </button>
      {expanded && (
        <pre className="mt-1 max-h-60 overflow-auto rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-terminal)] p-3 font-mono text-[12px] text-[var(--text-secondary)] whitespace-pre-wrap">
          {msg.content}
        </pre>
      )}
    </div>
  );
};

const TerminalResultCard: React.FC<{ msg: StoredMessage }> = ({ msg }) => {
  const [expanded, setExpanded] = useState(true);
  const exitMatch = msg.content.match(/Код выхода:\s*(-?\d+)/);
  const exitCode = exitMatch ? Number(exitMatch[1]) : null;
  const isOk = exitCode === 0;

  return (
    <div className="my-2 overflow-hidden rounded-[8px] border border-[var(--border-subtle)] bg-[var(--bg-surface)]">
      <button
        type="button"
        onClick={() => setExpanded((v) => !v)}
        className="flex w-full items-center justify-between border-b border-[var(--border-subtle)] px-3.5 py-2 text-xs"
      >
        <span className="flex items-center gap-2 font-medium text-[var(--text-primary)]">
          <Terminal className="h-3.5 w-3.5 text-[var(--accent)]" />
          <span>Терминал</span>
        </span>
        <div className="flex items-center gap-2">
          {exitCode !== null && (
            <span
              className={`rounded-[4px] px-1.5 py-0.5 font-mono text-[11px] ${
                isOk
                  ? "bg-[var(--success-bg)] text-[var(--success)]"
                  : "bg-[var(--danger-bg)] text-[var(--danger)]"
              }`}
            >
              exit {exitCode}
            </span>
          )}
          {expanded ? (
            <ChevronDown className="h-3.5 w-3.5 text-[var(--text-muted)]" />
          ) : (
            <ChevronRight className="h-3.5 w-3.5 text-[var(--text-muted)]" />
          )}
        </div>
      </button>
      {expanded && (
        <pre className="max-h-[260px] overflow-auto bg-[var(--bg-terminal)] p-3 font-mono text-[12px] leading-relaxed text-[var(--text-secondary)] whitespace-pre-wrap">
          {msg.content}
        </pre>
      )}
    </div>
  );
};

const GenericToolCard: React.FC<{ msg: StoredMessage }> = ({ msg }) => {
  const [expanded, setExpanded] = useState(false);

  return (
    <div className="my-1.5">
      <button
        type="button"
        onClick={() => setExpanded((v) => !v)}
        className="flex h-8 w-full items-center justify-between rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-surface)] px-3 text-left text-xs text-[var(--text-secondary)] hover:border-[var(--border-strong)] hover:text-[var(--text-primary)]"
      >
        <span className="flex min-w-0 items-center gap-2">
          {expanded ? (
            <ChevronDown className="h-3.5 w-3.5 shrink-0 text-[var(--text-muted)]" />
          ) : (
            <ChevronRight className="h-3.5 w-3.5 shrink-0 text-[var(--text-muted)]" />
          )}
          <Wrench className="h-3.5 w-3.5 shrink-0 text-[var(--accent)]" />
          <span className="truncate font-mono text-[12px]">
            {msg.toolName ?? "tool"}
          </span>
        </span>
      </button>
      {expanded && (
        <pre className="mt-1 max-h-60 overflow-auto rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-terminal)] p-3 font-mono text-[12px] text-[var(--text-secondary)] whitespace-pre-wrap">
          {msg.content}
        </pre>
      )}
    </div>
  );
};

const MAX_IMAGES = 10;

/** Неотправленное сообщение чата. */
interface Draft {
  input: string;
  attachments: AttachedFile[];
  images: ChatImage[];
  attachError: string | null;
  attaching: number;
}

const emptyDraft: Draft = {
  input: "",
  attachments: [],
  images: [],
  attachError: null,
  attaching: 0,
};

export const ChatView: React.FC<ChatViewProps> = ({
  chat,
  messages,
  streamingText,
  isGenerating,
  pendingApprovals,
  activity,
  error,
  activeProfile,
  workspacePath,
  onSendMessage,
  onRetry,
  onCancel,
  onRespondApproval,
  onOpenSettings,
}) => {
  const chatId = chat?.id ?? null;
  // У каждого чата свой черновик. Файл, который загрузился после перехода
  // в другой чат, попадает туда, где его прикрепили.
  const [drafts, setDrafts] = useState<Record<string, Draft>>({});
  const draftId = chatId ?? "";
  const { input, attachments, images, attachError, attaching } = drafts[draftId] ?? emptyDraft;
  const updateDraft = useCallback(
    (change: (draft: Draft) => Partial<Draft>) =>
      setDrafts((prev) => {
        const draft = prev[draftId] ?? emptyDraft;
        return { ...prev, [draftId]: { ...draft, ...change(draft) } };
      }),
    [draftId]
  );
  const setInput = (value: string) => updateDraft(() => ({ input: value }));
  const setAttachError = (value: string | null) => updateDraft(() => ({ attachError: value }));
  const [taskChanges, setTaskChanges] = useState<TaskChanges[]>([]);
  const textareaRef = useRef<HTMLTextAreaElement>(null);

  // Лента следует за ответом, пока пользователь не прокрутил её вверх.
  const feedRef = useRef<HTMLDivElement>(null);
  const contentRef = useRef<HTMLDivElement>(null);
  const follow = useRef(true);
  const lastClick = useRef(0);
  const [atBottom, setAtBottom] = useState(true);
  const scrollToBottom = useCallback(() => {
    const feed = feedRef.current;
    if (feed) feed.scrollTop = feed.scrollHeight;
    follow.current = true;
    setAtBottom(true);
  }, []);
  const measureScroll = useCallback(() => {
    const feed = feedRef.current;
    if (!feed) return;
    follow.current = feed.scrollHeight - feed.scrollTop - feed.clientHeight < 60;
    setAtBottom(follow.current);
  }, []);
  const keepAtBottom = useCallback(() => {
    if (follow.current) scrollToBottom();
  }, [scrollToBottom]);

  useLayoutEffect(scrollToBottom, [chatId, scrollToBottom]);
  useLayoutEffect(keepAtBottom, [
    keepAtBottom,
    messages,
    streamingText,
    pendingApprovals,
    error,
    isGenerating,
    taskChanges,
  ]);
  useEffect(() => {
    const feed = feedRef.current;
    const content = contentRef.current;
    if (!feed || !content) return;
    // Поле ввода выросло или окно изменилось: последнее сообщение остаётся на виду.
    const feedObserver = new ResizeObserver(keepAtBottom);
    feedObserver.observe(feed);
    // Картинки догружаются позже текста. Но если пользователь сам раскрыл карточку,
    // лента не должна убежать от неё вниз.
    const contentObserver = new ResizeObserver(() =>
      Date.now() - lastClick.current < 1000 ? measureScroll() : keepAtBottom()
    );
    contentObserver.observe(content);
    return () => {
      feedObserver.disconnect();
      contentObserver.disconnect();
    };
  }, [keepAtBottom, measureScroll]);

  // Список обновляется вместе с сообщениями: после каждой правки и в конце ответа.
  const loadTaskChanges = useCallback(async () => {
    return chatId ? api.listTaskChanges(chatId).catch(() => []) : [];
  }, [chatId]);
  useEffect(() => {
    let stale = false;
    void loadTaskChanges().then((list) => {
      if (!stale) setTaskChanges(list);
    });
    return () => {
      stale = true;
    };
  }, [loadTaskChanges, messages]);

  // Карточка правок стоит после последнего сообщения своей задачи.
  const renderTaskChanges = (index: number) => {
    const isLast = index === messages.length - 1;
    if (!chatId || (isLast ? isGenerating : messages[index + 1].role !== "user")) return null;
    let start = index;
    while (start >= 0 && messages[start].role !== "user") start--;
    const changes = taskChanges.find((t) => t.taskId === messages[start]?.id);
    if (!changes) return null;
    return (
      <TaskChangesCard
        chatId={chatId}
        changes={changes}
        disabled={isGenerating}
        onUndone={async () => setTaskChanges(await loadTaskChanges())}
      />
    );
  };

  // Auto-grow textarea up to 200px
  useEffect(() => {
    const el = textareaRef.current;
    if (!el) return;
    el.style.height = "auto";
    el.style.height = `${Math.min(el.scrollHeight, 200)}px`;
  }, [input, draftId]);

  const attachFile = async (path: string) => {
    if (!workspacePath) return;
    updateDraft((d) => ({ attaching: d.attaching + 1 }));
    try {
      const file = await api.readAttachedFile(workspacePath, path);
      updateDraft(({ attachments: prev }) => ({
        attachments: prev.some((a) => a.path === file.path) ? prev : [...prev, file],
      }));
    } catch (err) {
      setAttachError(String(err));
    } finally {
      updateDraft((d) => ({ attaching: d.attaching - 1 }));
    }
  };

  const handlePaste = async (e: React.ClipboardEvent) => {
    const files = Array.from(e.clipboardData.files).filter((f) =>
      f.type.startsWith("image/")
    );
    // Word и Excel кладут в буфер и текст, и его картинку. Тогда нужен текст.
    if (files.length === 0 || e.clipboardData.getData("text/plain")) return;
    e.preventDefault();
    setAttachError(null);
    if (activeProfile && !activeProfile.options.images) {
      setAttachError("В профиле этой модели изображения отключены.");
      return;
    }
    if (images.length + files.length > MAX_IMAGES) {
      setAttachError(`К сообщению можно добавить до ${MAX_IMAGES} изображений.`);
      return;
    }
    updateDraft((d) => ({ attaching: d.attaching + 1 }));
    try {
      for (const file of files) {
        const image = await api.prepareImage(await readImage(file));
        updateDraft((d) => ({ images: [...d.images, image] }));
      }
    } catch (err) {
      setAttachError(String(err));
    } finally {
      updateDraft((d) => ({ attaching: d.attaching - 1 }));
    }
  };

  const mentions = useFileMentions({
    input,
    setInput,
    textareaRef,
    workspacePath,
    onPick: (path) => {
      setAttachError(null);
      void attachFile(path);
    },
  });

  const handleAttachFile = async () => {
    setAttachError(null);
    if (!workspacePath) {
      setAttachError("Сначала выберите рабочую папку (Workspace) в сайдбаре.");
      return;
    }
    const selected = await open({
      multiple: true,
      defaultPath: workspacePath,
      title: "Прикрепить файл из проекта",
    });
    if (!selected) return;
    const paths = Array.isArray(selected) ? selected : [selected];

    for (const fullPath of paths) {
      await attachFile(fullPath);
    }
  };

  const isEmpty = !input.trim() && attachments.length === 0 && images.length === 0;
  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = input.trim();
    if (isEmpty || isGenerating || attaching > 0) return;
    updateDraft(() => emptyDraft);
    scrollToBottom();
    onSendMessage(trimmed, attachments, images);
  };

  const handleKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if (mentions.handleKeyDown(e)) return;
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      handleSubmit(e);
    }
  };

  return (
    <div className="flex flex-1 flex-col overflow-hidden bg-[var(--bg-canvas)]">
      {/* Message feed */}
      <div
        ref={feedRef}
        onScroll={measureScroll}
        onClickCapture={() => {
          lastClick.current = Date.now();
        }}
        className="flex-1 overflow-y-auto px-6 py-6"
      >
        <div ref={contentRef} className="mx-auto max-w-3xl space-y-4">
          {messages.length === 0 && !streamingText && (
            <div className="flex flex-col items-center justify-center py-24 text-center">
              <JesseLogo size={52} className="mb-4" />
              <h2 className="text-lg font-semibold text-[var(--text-primary)]">
                Привет! Я Jesse
              </h2>
              <p className="mt-1.5 max-w-md text-sm text-[var(--text-secondary)]">
                Локальный AI-напарник для работы с кодом, файлами, терминалом
                Windows и MCP-серверами.
              </p>
              {!activeProfile && (
                <button
                  type="button"
                  onClick={() => onOpenSettings("profiles")}
                  className="mt-5 rounded-[6px] bg-[var(--accent)] px-4 py-2 text-xs font-medium text-[var(--accent-foreground)] hover:bg-[var(--accent-hover)]"
                >
                  Подключить шлюз / модель
                </button>
              )}
            </div>
          )}

          {messages.map((msg, idx) => {
            const renderMessage = () => {
              if (msg.role === "tool") {
                const name = msg.toolName ?? "";
                if (
                  name === "read_file" ||
                  name === "list_dir" ||
                  name === "search_files"
                ) {
                  // Find preceding assistant message with toolCallsJson
                  let prevToolCallsJson: string | null = null;
                  for (let j = idx - 1; j >= 0; j--) {
                    if (messages[j].role === "assistant") {
                      prevToolCallsJson = messages[j].toolCallsJson;
                      break;
                    }
                  }
                  return (
                    <QuietToolPill
                   
                      msg={msg}
                      prevToolCallsJson={prevToolCallsJson}
                    />
                  );
                }
                if (name === "run_terminal") {
                  return <TerminalResultCard msg={msg} />;
                }
                return <GenericToolCard msg={msg} />;
              }

              const isUser = msg.role === "user";
              if (!isUser && !msg.content.trim()) {
                return null;
              }

              if (isUser) {
                const { text, files } = splitAttachments(msg.content);
                return (
                  <div
                 
                    className="rounded-[8px] border border-[var(--border-subtle)] border-l-2 border-l-[var(--accent)] bg-[var(--bg-surface)] px-4 py-3 text-[14px] text-[var(--text-primary)]"
                  >
                    {text && <div className="whitespace-pre-wrap break-words">{text}</div>}
                    <AttachedFiles files={files} />
                    <MessageImages message={msg} />
                  </div>
                );
              }

              return (
                <div className="py-1 text-[14px]">
                  <MarkdownRenderer content={msg.content} />
                </div>
              );
            };
            return (
              <Fragment key={msg.id}>
                {renderMessage()}
                {renderTaskChanges(idx)}
              </Fragment>
            );
          })}

          {/* Streaming assistant output directly on bg-canvas */}
          {streamingText && (
            <div className="py-1 text-[14px]">
              <MarkdownRenderer content={streamingText} />
            </div>
          )}

          {/* Pending approvals */}
          {pendingApprovals.map((req) => (
            <ApprovalCard
              key={req.approvalId}
              request={req}
              onRespond={onRespondApproval}
            />
          ))}

          {isGenerating && pendingApprovals.length === 0 && <ActivityStatus label={activity} />}

          {error && (
            <ErrorCard
              error={error}
              onRetry={onRetry}
              onChangeModel={() => onOpenSettings("profiles")}
            />
          )}
        </div>
      </div>

      {/* Input Dock */}
      <div className="relative px-6 pb-5 pt-2">
        {!atBottom && (
          <button
            type="button"
            onClick={scrollToBottom}
            className="absolute bottom-full left-1/2 mb-2 inline-flex -translate-x-1/2 items-center gap-1.5 rounded-full border border-[var(--border-strong)] bg-[var(--bg-elevated)] px-3 py-1 text-xs font-medium text-[var(--text-primary)] hover:border-[var(--text-muted)]"
          >
            <ArrowDown className="h-3.5 w-3.5" />
            Вниз
          </button>
        )}
        {chat && (chat.usage?.requests > 0 || chat.compactBefore > 0) && (
          <UsageBar chat={chat} busy={isGenerating} send={onSendMessage} />
        )}
        <form
          onSubmit={handleSubmit}
          className="relative mx-auto max-w-3xl rounded-[8px] border border-[var(--border-strong)] bg-[var(--bg-surface)] focus-within:border-[var(--accent)]"
        >
          <FileMentions mentions={mentions} />

          {/* Attached files chips */}
          {attachments.length > 0 && (
            <div className="flex flex-wrap gap-1.5 border-b border-[var(--border-subtle)] px-3 py-2">
              {attachments.map((file) => (
                <span
                  key={file.path}
                  title={file.path}
                  className="inline-flex items-center gap-1.5 rounded-[4px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] px-2 py-0.5 font-mono text-[11px] text-[var(--text-primary)]"
                >
                  <FileText className="h-3 w-3 text-[var(--accent)]" />
                  <span>{file.name}</span>
                  <button
                    type="button"
                    onClick={() =>
                      updateDraft((d) => ({
                        attachments: d.attachments.filter((a) => a.path !== file.path),
                      }))
                    }
                    className="text-[var(--text-muted)] hover:text-[var(--danger)]"
                  >
                    <X className="h-3 w-3" />
                  </button>
                </span>
              ))}
            </div>
          )}

          {images.length > 0 && (
            <div className="flex flex-wrap gap-2 border-b border-[var(--border-subtle)] px-3 py-2">
              {images.map((image, index) => (
                <div key={index} className="relative">
                  <img
                    src={imageSource(image)}
                    alt={`Изображение ${index + 1}`}
                    className="h-16 max-w-40 rounded-[4px] border border-[var(--border-subtle)] object-contain"
                  />
                  <button
                    type="button"
                    aria-label={`Убрать изображение ${index + 1}`}
                    onClick={() =>
                      updateDraft((d) => ({ images: d.images.filter((_, i) => i !== index) }))
                    }
                    className="absolute -right-1.5 -top-1.5 rounded-full border border-[var(--border-strong)] bg-[var(--bg-elevated)] p-0.5 text-[var(--text-secondary)] hover:text-[var(--danger)]"
                  >
                    <X className="h-3 w-3" />
                  </button>
                </div>
              ))}
            </div>
          )}

          {attachError && (
            <div className="border-b border-[var(--border-subtle)] bg-[var(--danger-bg)] px-3 py-1.5 text-xs text-[var(--danger)]">
              {attachError}
            </div>
          )}

          <textarea
            ref={textareaRef}
            value={input}
            onChange={(e) => {
              setInput(e.target.value);
              mentions.trackCaret(e);
            }}
            onSelect={mentions.trackCaret}
            onBlur={mentions.close}
            onPaste={handlePaste}
            onKeyDown={handleKeyDown}
            {...mentions.inputProps}
            rows={2}
            placeholder={
              workspacePath
                ? "Напишите задачу для Jesse. @ — добавить файл"
                : "Напишите задачу для Jesse..."
            }
            className="max-h-[200px] min-h-[52px] w-full resize-none bg-transparent px-3.5 pt-3 pb-2 text-[14px] text-[var(--text-primary)] placeholder:text-[var(--text-muted)] outline-none"
          />

          {/* Bottom bar inside Input Dock */}
          <div className="flex items-center justify-between border-t border-[var(--border-subtle)] px-3 py-2">
            <div className="flex min-w-0 items-center gap-1">
              <button
                type="button"
                onClick={handleAttachFile}
                title="Прикрепить файл из проекта"
                className="inline-flex shrink-0 items-center gap-1.5 rounded-[6px] px-2 py-1 text-xs text-[var(--text-secondary)] hover:bg-[var(--bg-elevated)] hover:text-[var(--text-primary)]"
              >
                <Paperclip className="h-3.5 w-3.5" />
                <span>Прикрепить файл</span>
              </button>
              {activeProfile?.protocol === "chatgpt" && (
                <span className="flex min-w-0 items-center gap-1.5 px-2 py-1 text-xs text-[var(--text-secondary)]">
                  <span className="whitespace-nowrap">По подписке ChatGPT</span>
                  <button
                    type="button"
                    onClick={() => api.chatGptOpenUsage().catch((err) => setAttachError(String(err)))}
                    className="shrink-0 text-[var(--accent)] hover:underline"
                  >
                    Управлять расходом
                  </button>
                </span>
              )}
              <RulesBadge workspacePath={workspacePath} refreshKey={isGenerating} />
            </div>

            <div className="flex shrink-0 items-center gap-3">
              <span
                className={`hidden whitespace-nowrap text-[11px] text-[var(--text-muted)] ${
                  activeProfile?.protocol === "chatgpt" ? "" : "lg:inline"
                }`}
              >
                Enter — отправить · Shift+Enter — строка
              </span>
              {isGenerating ? (
                <button
                  type="button"
                  onClick={onCancel}
                  className="inline-flex items-center gap-1.5 rounded-[6px] bg-[var(--danger)] px-3.5 py-1.5 text-xs font-medium text-[var(--accent-foreground)] hover:opacity-90"
                >
                  <Square className="h-3 w-3 fill-current" />
                  <span>Стоп</span>
                </button>
              ) : (
                <button
                  type="submit"
                  disabled={attaching > 0 || isEmpty}
                  className="inline-flex items-center gap-1.5 rounded-[6px] bg-[var(--accent)] px-3.5 py-1.5 text-xs font-medium text-[var(--accent-foreground)] hover:bg-[var(--accent-hover)] disabled:cursor-not-allowed disabled:opacity-45"
                >
                  <Send className="h-3.5 w-3.5" />
                  <span>Отправить</span>
                </button>
              )}
            </div>
          </div>
        </form>
      </div>
    </div>
  );
};

function UsageBar({ chat, busy, send }: { chat: ChatSummary; busy: boolean; send: ChatViewProps["onSendMessage"] }) {
  const u = chat.usage;
  const percent = u.window ? Math.round(100 * u.lastInput / u.window) : 0;
  const format = (n: number) => n.toLocaleString("ru-RU");
  const price = (n: number | null) => n == null ? "тариф не задан" : "$" + n.toFixed(5);
  return (
    <div className="mx-auto mb-2 flex max-w-3xl flex-wrap items-center gap-x-4 gap-y-1 px-1 text-[11px] tabular-nums text-[var(--text-secondary)]">
      {u.requests > 0 && <>
        <span className="flex items-center gap-2" title={"Вход последнего запроса: " + format(u.lastInput) + " из " + format(u.window)}>
          <span className="h-1 w-14 overflow-hidden rounded-full bg-[var(--border-strong)]">
            <span className="block h-full bg-[var(--accent)]" style={{width: Math.min(percent, 100) + "%"}} />
          </span>
          Контекст {u.estimated ? "≈" : ""}{percent}%
        </span>
        <span title="Сумма по чату с учётом вызовов инструментов">{u.estimated && "≈ "}↑ {format(u.input)} · ↓ {format(u.output)} ток.</span>
        <span title={"Последний запрос: " + price(u.lastCost) + ". Расчёт без скидок и кэша."}>
          Чат {u.cost != null && "≈ "}{price(u.cost)}
        </span>
        {u.omitted > 0 && <span title="Сообщения вне последнего запроса">Вне окна: {u.omitted}</span>}
      </>}
      <button type="button" className="ml-auto text-[var(--accent)] disabled:opacity-50" disabled={busy}
        title="История остаётся в чате. /compact исключит её из следующих запросов, /restore вернёт в пределах окна."
        onClick={() => send(chat.compactBefore ? "/restore" : "/compact", [])}>
        {chat.compactBefore ? "Вернуть историю" : "Очистить контекст"}
      </button>
    </div>
  );
}
