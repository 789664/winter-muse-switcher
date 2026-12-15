// Sidebar UI: account list, quota display, add/switch/refresh/delete.
//
// All server- or user-supplied strings (display name, quota label) are
// untrusted input rendered via textContent only — never innerHTML.
// This window holds IPC commands, so an XSS here would reach them.
// No bundler in this project: a bare "@tauri-apps/api/core" import would
// survive tsc into dist/main.js and fail to resolve in the WebView,
// killing the whole script (found on real Windows device, 2026-12-15).
// Use the global Tauri API instead (withGlobalTauri in tauri.conf.json).
declare global {
  interface Window {
    __TAURI__: {
      core: {
        invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T>;
      };
    };
  }
}
const invoke = window.__TAURI__.core.invoke;
export {};
interface Quota { percent_used: number|null; resets_at: number|null; tier: string|null; label: string|null }
interface Account { id: string; name: string; quota: Quota|null; quota_at: number|null }
const list = document.getElementById("list")!;
const msg = document.getElementById("msg")!;
function el(tag: string, text: string): HTMLElement { const e = document.createElement(tag); e.textContent = text; return e; }
async function render(): Promise<void> {
  // list_accounts rejects when storage.json is corrupt: surface the
  // error instead of showing a silently emptied list (must-fix 3).
  const accounts = await invoke<Account[]>("list_accounts").catch((e) => { showErr(e); return [] as Account[]; });
  list.replaceChildren();
  for (const a of accounts) {
    const row = document.createElement("div");
    row.append(el("strong", a.name));
    // label/name are untrusted: textContent only, never innerHTML (Karina P0)
    row.append(el("span", a.quota?.label ?? (a.quota?.percent_used != null ? ` 已用 ${a.quota.percent_used}%` : " 額度 —")));
    const open = el("button", "開啟"); open.onclick = () => invoke("switch_account", { id: a.id }).catch(showErr);
    const refresh = el("button", "刷新額度"); refresh.onclick = async () => { await invoke("refresh_quota", { id: a.id }).catch(showErr); render(); };
    const del = el("button", "刪除"); del.onclick = async () => {
      // Deletion permanently removes the account's login data store:
      // explicit confirmation naming the account (must-fix 1). The
      // backend also refuses unconfirmed deletions.
      if (!window.confirm(`確定刪除帳號「${a.name}」？其登入資料區會被永久刪除，無法復原。`)) return;
      await invoke("remove_account", { id: a.id, confirmed: true }).catch(showErr); render();
    };
    row.append(open, refresh, del); list.append(row);
  }
}
function showErr(e: unknown): void { msg.textContent = String(e); }
document.getElementById("add")!.onclick = async () => {
  const input = document.getElementById("name") as HTMLInputElement;
  await invoke("add_account", { name: input.value }).catch(showErr); input.value = ""; render();
};
render();
