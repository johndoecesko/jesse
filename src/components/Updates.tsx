import { useEffect, useState } from "react";
import { api } from "../api";

const key = "jesse.checkUpdates";

export function Updates({ settings = false }: { settings?: boolean }) {
  const [enabled, setEnabled] = useState(() => localStorage.getItem(key) === "true");
  const [version, setVersion] = useState<string | null>(null);
  const [status, setStatus] = useState("");
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (settings || !enabled) return;
    let active = true;
    const timer = setTimeout(() => {
      api.checkUpdate().then(v => { if (active) setVersion(v); }).catch(() => {});
    }, 2500);
    return () => { active = false; clearTimeout(timer); };
  }, [enabled, settings]);

  const check = async () => {
    setBusy(true);
    setStatus("Проверяем GitHub Releases…");
    try {
      const latest = await api.checkUpdate();
      setVersion(latest);
      setStatus(latest ? "" : "Установлена актуальная версия.");
    } catch (e) { setStatus(String(e)); }
    finally { setBusy(false); }
  };

  const install = async () => {
    if (!version) return;
    setBusy(true);
    setStatus("Загрузка и проверка подписи…");
    try {
      await api.installUpdate(version);
      setStatus("Установщик запущен.");
    } catch (e) { setStatus(String(e)); }
    finally { setBusy(false); }
  };

  if (!settings && !version) return null;
  return (
    <section className="flex flex-wrap items-center gap-3 border-b border-[var(--border-subtle)] bg-[var(--bg-surface)] p-3 text-xs text-[var(--text-secondary)]">
      {settings && <>
        <label className="flex items-center gap-2">
          <input type="checkbox" checked={enabled} onChange={e => {
            localStorage.setItem(key, String(e.target.checked));
            setEnabled(e.target.checked);
          }} />
          Проверять обновления на GitHub при запуске
        </label>
        <button type="button" disabled={busy} onClick={check} className="ml-auto text-[var(--accent)]">Проверить сейчас</button>
      </>}
      {version && <>
        <span>Доступна Jesse {version}. Сохраните работу перед установкой.</span>
        <button type="button" disabled={busy} onClick={install} className="text-[var(--accent)]">Установить и перезапустить</button>
        <button type="button" disabled={busy} onClick={() => {setVersion(null); setStatus("");}}>Позже</button>
      </>}
      {status && <span role="status">{status}</span>}
    </section>
  );
}
