import React, { useEffect, useState } from "react";
import { Loader2 } from "lucide-react";
import { api } from "../api";
import type { ChatGptStatus } from "../types";

const secondary =
  "rounded-[6px] border border-[var(--border-subtle)] bg-[var(--bg-elevated)] px-2.5 py-1 text-[var(--text-secondary)] hover:text-[var(--text-primary)]";

/** Вход в ChatGPT, чтобы оплачивать запросы подпиской. */
export const ChatGptAccount: React.FC<{ onRefreshProfiles: () => Promise<void> }> = ({
  onRefreshProfiles,
}) => {
  const [status, setStatus] = useState<ChatGptStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [welcome, setWelcome] = useState(false);
  const [message, setMessage] = useState<string | null>(null);

  useEffect(() => {
    api.chatGptStatus().then(setStatus, (err) => setMessage(String(err)));
    // Закрытые настройки не должны оставлять незавершённый вход.
    return () => void api.chatGptCancelLogin();
  }, []);

  const run = async (action: () => Promise<void>) => {
    setBusy(true);
    setMessage(null);
    try {
      await action();
    } catch (err) {
      setMessage(String(err));
    } finally {
      setStatus(await api.chatGptStatus().catch(() => null));
      setBusy(false);
    }
  };

  const login = () =>
    run(async () => {
      const result = await api.chatGptLogin();
      await onRefreshProfiles();
      setWelcome(result.plan);
    });

  const logout = () =>
    run(async () => {
      setWelcome(false);
      const revoked = await api.chatGptLogout();
      if (!revoked) {
        setMessage(
          "Вход удалён с этого компьютера, но OpenAI не подтвердил отзыв доступа. Отключите Jesse в настройках ChatGPT."
        );
      }
    });

  const ready = status?.signedIn && status.plan;
  return (
    <section className="space-y-2 rounded-[8px] border border-[var(--border-subtle)] bg-[var(--bg-canvas)] p-3.5 text-xs text-[var(--text-secondary)]">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="min-w-0">
          <h3 className="font-semibold text-[var(--text-primary)]">Подписка ChatGPT</h3>
          <p>
            {ready
              ? `Вход выполнен${status.email ? `: ${status.email}` : ""}`
              : status?.signedIn
                ? "Вход выполнен, но доступ к подписке не разрешён. Войдите ещё раз и разрешите его."
                : "Используйте план Plus или Pro вместо API-ключа."}
          </p>
        </div>
        <div className="flex items-center gap-1.5">
          {busy && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
          {busy && !status?.signedIn && (
            <button type="button" onClick={() => void api.chatGptCancelLogin()} className={secondary}>
              Отмена
            </button>
          )}
          {!ready && (
            <button
              type="button"
              disabled={busy}
              onClick={login}
              className="rounded-[6px] bg-[var(--accent)] px-3 py-1.5 font-medium text-[var(--accent-foreground)] hover:bg-[var(--accent-hover)] disabled:opacity-50"
            >
              Продолжить с ChatGPT
            </button>
          )}
          {status?.signedIn && (
            <>
              <button
                type="button"
                onClick={() => api.chatGptOpenUsage().catch((err) => setMessage(String(err)))}
                className={secondary}
              >
                Управлять расходом
              </button>
              <button type="button" disabled={busy} onClick={logout} className={secondary}>
                Выйти
              </button>
            </>
          )}
        </div>
      </div>
      {busy && !status?.signedIn && <p>Завершите вход в браузере.</p>}
      {welcome && (
        <div className="flex items-center justify-between gap-3 rounded-[6px] bg-[var(--accent-muted)] p-2.5 text-[var(--text-primary)]">
          <p>
            <b>Вы используете подписку ChatGPT.</b> Запросы в профилях «Подписка ChatGPT» расходуют её
            лимиты. Лимит для Jesse можно задать в настройках ChatGPT.
          </p>
          <button type="button" onClick={() => setWelcome(false)} className={secondary}>
            Понятно
          </button>
        </div>
      )}
      {message && (
        <p role="alert" className="text-[var(--danger)]">
          {message}
        </p>
      )}
    </section>
  );
};
