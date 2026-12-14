# winter-muse-switcher ❄️

[![CI](https://github.com/789664/winter-muse-switcher/actions/workflows/ci.yml/badge.svg)](https://github.com/789664/winter-muse-switcher/actions/workflows/ci.yml)
[![License: Apache-2.0](https://img.shields.io/badge/License-Apache--2.0-blue.svg)](LICENSE)

**只做兩件事的 Muse 桌面帳號切換器：切帳號、看額度。其他都不做。**

A minimal, security-first desktop account switcher for [Muse](https://muse.ai).
It does exactly two things — switch accounts and show quota — and deliberately
nothing else. Built with Tauri 2 (Rust + TypeScript), Windows/macOS first.

> ⚠️ 驗證階段（validation build）：尚未完成實機驗證，CI 產物未簽章。
> 只用低價值備用帳號測試，**不要**登入主帳號或重要帳號。
> Not yet real-device verified; CI artifacts are unsigned. Use low-value
> backup accounts only — never your main account.

---

## 為什麼做這個 / Why

社群上已有功能豐富的多帳號管理器（例如
[ldjx7/multi-agent-account-manager（叠号）](https://github.com/ldjx7/multi-agent-account-manager)），
整合了 A2A 指揮、auto-approve、computer use、瀏覽器擴充、雲端同步、代理池等能力。
我們做過一次唯讀安全審計：原版程式碼本身沒有發現遙測或 cookie 外送路徑，
風險主要在**權限設計**——高權限功能預設開啟、明文憑證儲存、信任域過大。

winter-muse-switcher 是「抽核心、砍高危」的精簡版：

| | 叠号（原版） | winter-muse-switcher |
|---|---|---|
| 切帳號 + 額度看板 | ✅ | ✅ |
| A2A 指揮 / 群聊 | ✅ | ❌ 不做 |
| auto-approve（自動核准） | ✅ | ❌ 不做——核准永遠由人按 |
| computer use / 瀏覽器擴充 | ✅ | ❌ 不做 |
| cookie / 憑證雲端同步 | ✅ | ❌ 不做——憑證不離開本機 WebView 資料區 |
| 代理池 / 繞風控 | ✅ | ❌ 不做 |
| 儲存檔內容 | 帳號 + 同步口令 + token 等 | 只有 UUID、顯示名、額度快取 |
| 預設權限姿態 | 高權限功能預設開 | 最小權限，綁不了就拒絕 |

設計原則：**功能少一點，每道都有門。** 完整設計與審計結論見
[DESIGN.md](DESIGN.md)（v1.1，含第二位審計者的 P0/P1 補強）。

## 功能 / Features

已實作（驗證版）：

- **帳號隔離切換**：每個帳號獨立 WebView 資料區
  （macOS `WKWebsiteDataStore` / Windows WebView2 user data folder），
  同時只活一個帳號視窗，避免串號。
- **額度顯示**：用帳號自己的 cookie 向 muse.ai 唯讀查詢用量百分比、
  重置時間與方案；讀不到就降級顯示，不影響切換。
- **帳號管理**：新增、改名、刪除。刪除前有明確確認對話框（後端也拒絕未確認的刪除）；
  刪除時清理 profile 資料區並驗證（macOS 資料區移除尚待實機確認，見已知限制）。
- **導航白名單**：帳號視窗只允許列舉的 https host（muse.ai 與登入流程
  需要的 Google/Apple/Meta 網域），無萬用子域。

Roadmap（規格已定、尚未實作，見 [SPEC-ADDENDUM-20261213.md](SPEC-ADDENDUM-20261213.md)）：

- **智慧切換**：依剩餘額度排序，一鍵切到剩餘最多的帳號
  （過期或讀取失敗的額度不參與候選；切換仍由使用者觸發）。
- **額度警報**：剩餘低於門檻（預設 10%）或重置時，系統原生通知提醒，
  同一週期只通知一次。

明確不做：自動送訊息、自動核准、逆向對話 API、憑證同步、代理、多平台
（只支援 Muse）。

## 安全設計 / Security

威脅模型與完整邊界見 DESIGN.md §5。重點：

- **不存憑證**：儲存檔只有 UUID、顯示名、額度快取（Unix 權限 600、原子寫入；
  Windows 依使用者目錄預設 ACL）。
  Cookie 只存在 OS 保護的 WebView 資料區與記憶體，不落地副本、不外送。
- **Cookie 邊界**：額度查詢只送 muse.ai 本域、Secure 的 cookie
  （不另外檢查 cookie 過期時間，過期 cookie 由 muse.ai 回應處理）；
  顯式 `no_proxy`（環境 proxy 看不到 cookie）；禁止重導向，
  跨 host 不帶 cookie；cookie 值做 CRLF/header injection 清洗。
- **Popup 一律拒絕**：v1 無法把 popup 綁到帳號資料區，綁不了就 Deny，
  不落入共享預設資料區。
- **路徑穿越防護**：帳號 UUID 嚴格解析，profile 路徑 canonicalize 後
  必須落在 `profiles/` 底下，拒絕 symlink，刪除前再驗一次。
- **XSS 防護**：伺服器回應的 label 與顯示名都是不可信輸入，前端只用
  `textContent` 渲染，CSP 禁 inline script。
- **抓取邊界**：額度 action ID 自動發現只抓 muse.ai 同源
  `/_next/static/*.js`，有大小/數量/逾時上限，發現請求不帶 cookie，
  解析有深度與節點上限。
- **外部連結**：只允許 http/https scheme 開系統瀏覽器，拒 `file:` 與
  自訂 protocol；Windows 走 ShellExecuteW，不經 shell。
- **macOS 版本閘門**：資料區隔離需要 macOS 14+；低於 14 時開啟帳號會被
  明確阻擋並報錯，不會靜默退化成共享資料區。
- **儲存檔損壞不靜默清空**：`storage.json` 損壞時保留原檔、另存
  `storage.json.corrupt-<時間戳>` 備份、明確報錯，且在修復前拒絕一切
  帳號變更，避免覆寫掉損壞檔、遺失帳號清單。
- **誠實 UA**：`winter-muse-switcher/0.1`，不偽裝瀏覽器。
- **CI 安全檢查**：GitHub Actions 跑三平台建置、單元測試、
  `cargo audit` 與 `npm audit`。

發現安全問題請開 issue 描述（不要貼出任何 cookie/token），或先私下聯絡
repo 擁有者。我們歡迎外部審計——設計文件就是為此公開的。

## 建置 / Build

前置需求（Tauri 2）：

- Rust stable（rustup）
- Node.js 20+ 與 npm
- 平台依賴：Windows 需 WebView2（Win10/11 多半內建）與 MSVC；
  macOS 需 Xcode Command Line Tools（macOS 14+ 才有資料區隔離 API）；
  Linux 需 webkit2gtk 等套件，見 [Tauri prerequisites](https://tauri.app/start/prerequisites/)

```bash
npm install
npm run build        # 前端 TypeScript 編譯到 dist/
npx tauri build      # 打包桌面程式（未簽章）
# 開發模式：
npx tauri dev
```

CI 在每次 push 跑 Windows/macOS/Ubuntu 的 `cargo test` + debug build 與 audit，
狀態見上方徽章。CI 只驗 debug build，`tauri build` 打包（bundle/icon 路徑）
未被 CI 驗證；CI 產物為 debug、未簽章。

## 使用 / Usage

1. 開啟程式，輸入顯示名新增帳號（顯示名只是本機標籤，不是帳號憑證）。
2. 點「開啟」進帳號視窗，在裡面正常登入 Muse。
3. 登入後點「刷新額度」，側邊欄顯示已用百分比。
4. 切換帳號點另一個帳號的「開啟」；前一個帳號視窗會關閉，
   登入狀態保留在各自的資料區。
5. 刪除帳號會一併清理其 profile 資料區（macOS 資料區移除尚待實機確認，
   見下方限制）。

再次提醒：**只用低價值備用帳號**。多帳號使用本身可能觸發平台風控，
請自行評估，勿用於主帳號。

## 已知限制 / Known limitations

- **實機驗證未完成**：Google 登入在 embedded WebView 是否被擋、
  額度查詢參數（`includeAgreement=false`）語意、雙帳號切換不串號、
  重啟保留登入，都還在實機檢查清單上（DESIGN.md 驗證章節）。
- **Popup 登入流程不支援**：需要 popup 的 OAuth 流程在 v1 會被拒絕。
- **額度讀取可能失效**：它依賴 muse.ai 前端的 Server Action，
  前端改版可能讓讀取失敗；設計上降級為「額度 —」，切換不受影響。
- **macOS 刪除清理**：WKWebsiteDataStore 的移除尚未實作/驗證，
  刪除帳號後資料區可能殘留；新帳號用新 UUID 不會重用識別碼，
  但在實機確認前不宣稱資料已完全刪除。
- **未簽章**：CI 產物沒有程式碼簽章，Windows SmartScreen / macOS
  Gatekeeper 會警告；請自行從原始碼建置或評估風險。若使用 CI
  artifact，請先核對 SHA-256：下載後在本機算雜湊
  （Windows `Get-FileHash <檔案>`、macOS/Linux `shasum -a 256 <檔案>`），
  與該次 Actions run 頁面 artifact 顯示的 digest 比對一致再執行；
  雜湊只能證明檔案與 CI 產物相同，不能證明產物本身安全，
  重要帳號仍勿登入。
- **Placeholder icon**：repo 圖示由 `build.rs` 在建置時生成純色 placeholder
  （512x512），正式發布前須換成正式圖示，勿默默出貨純色圖示。
- **Linux**：可建置，但帳號隔離走 data directory，實機行為未驗證。
- **macOS 13 以下**：不支援帳號隔離，開啟帳號會被阻擋（見安全設計）。

## 授權與致謝 / License & credits

Apache-2.0，見 [LICENSE](LICENSE) 與 [NOTICE](NOTICE)。

額度讀取協定部分衍生自
[ldjx7/multi-agent-account-manager](https://github.com/ldjx7/multi-agent-account-manager)
v0.7.0（Apache-2.0），已依授權保留版權聲明並標明修改
（誠實 UA、cookie 邊界、no_proxy、禁重導向、抓取邊界、解析上限）。
感謝原作者的開源工作；本專案的取捨（砍高危功能）是我們自己的設計決定，
不代表原專案有問題。

## 貢獻 / Contributing

歡迎 issue 與 PR，尤其：

- 安全審計意見（請附檔案/行號與重現方式，勿貼憑證）
- 實機驗證回報（平台、OS 版本、登入方式、結果）
- 額度讀取失效時的 muse.ai 前端變化線索

新增高權限功能（自動核准、憑證同步、代理等）的 PR 會被婉拒——
那是這個專案存在的前提，不是待辦事項。
