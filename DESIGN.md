# winter-muse-switcher 設計文件（桌面版・驗證階段）

- 日期：2026-12-13
- 狀態：設計稿，待 YU 確認後進入驗證版實作
- 版本：v1.1（2026-12-13）——Karina 設計審計 P0 五項、P1 六項、成本與停損量測定義補入，標「Karina 審計 2026-12-13 補入」處即是；設計方向未變
- 預算：驗證階段硬上限 2.5% 週額度（順利約 2%、正常摩擦 3–4% 的估計見 §6.1；到上限未過 V1/V2 即停報 YU）；桌面完整版估計 7–15% 僅作量級參考（見 §6）
- 依據：叠号 `ldjx7/multi-agent-account-manager` v0.7.0（commit `cd2d411`）唯讀快照
  唯讀快照，及內部安全審計報告（2026-12-13）
- 範圍：Muse only、桌面 Windows/macOS 先行、只做「切帳號 + 看額度」
- 授權：叠号為 Apache-2.0，抽取程式碼須保留版權聲明與授權檔、標明修改（見 §5.6）

---

## 0. 結論先行

1. **額度讀取不需要 Noise/Protobuf。** 叠号讀 Muse 額度走的是普通 HTTPS：
   用帳號 WebView 的 cookie，向 `https://muse.ai/` 發 Next.js Server Action
   請求，解析 RSC 回應裡的 `subscription.usage`。Noise（`wss://hatch.metaaivm.com/v1/noise`）
   是它「直連對話 / 群聊 / auto-approve」用的，我們全部丟棄，連帶丟掉
   `snow`、`tokio-tungstenite`、protobuf 編解碼與 gateway token 取得流程。
   這大幅降低抽取難度與攻擊面。
2. **桌面隔離是 Tauri 2 內建能力，不需要自研。** macOS 用
   `data_store_identifier(uuid_bytes)`（WKWebsiteDataStore，macOS 14+），
   Windows 用 `data_directory(profile_dir)`（WebView2 user data folder）。
   叠号正是這樣做的；但它有一個我們必須修的洞：**popup 視窗沒有設定
   data store / data directory**，落入預設共享資料區（§2.4）。
3. **一萬行目標寬裕。** 核心抽取 + 重寫外殼估計 6,500–8,500 行（含測試），
   主要不確定性不在行數，在「額度 Server Action 是否長期穩定」與
   「Windows/macOS 實機 WebView 行為」兩件事——這正是驗證階段要先證明的。

---

## 1. 額度讀取協議子集

### 1.1 叠号怎麼做（`src-tauri/src/protocol_muse.rs`，全檔 5,326 行）

額度路徑只佔其中約 440 行（L93–L532），流程如下：

1. **認證材料 = WebView 的 cookie header。** 從該帳號的隔離 WebView 資料區
   讀出 `muse.ai` 的 cookie，組裝成 `Cookie:` header（來源見 §2.3）。
   沒有另外的 token、沒有 OAuth、沒有 Noise 握手。
2. **先驗登入狀態**：`POST https://muse.ai/api/auth/check`（`auth_check`, L137），
   帶 cookie + 仿瀏覽器 header（Origin/Referer/sec-ch-ua 等，`muse_headers`, L93）。
   401/403 → 判定登入過期。
3. **讀額度**：`POST https://muse.ai/`，header 帶
   `next-action: <action_id>`、`accept: text/x-component`，body 為
   `[{"includeAgreement":true}]`（`post_muse_sub_action`, L458）。
   這是 Next.js Server Action（`fetchSubscriptionAction`）的呼叫格式。
   （Karina 審計 2026-12-13 補入）`includeAgreement:true` 語意須確認：若等於替使用者
   同意某種協議，屬代操作，須改 false 實測或經 YU 知情。列入驗證第一天檢查項。
4. **解析 RSC 回應**：逐行找 JSON，遞迴搜尋含 `subscription.usage` 的節點
   （`parse_muse_subscription_response` L378、`find_muse_sub_in_value` L351、
   `map_muse_subscription_value` L200）。取出：
   - `usage.percentUsed`（已用百分比）、`usage.state`、`usage.quotaStatus`
   - `usage.resetsAt`（重置時間，epoch 秒/毫秒皆可，`format_muse_reset_epoch` L171）
   - `tier.name` / `subscriptionType`（方案名）
   - `topupBalance` / `topupTotal`（額外額度）
   - 各種 `*Label` 顯示字串（可直接沿用官方文案）
   結果封裝為 `MuseAccountStatus { quota_text, quota_percent, quota_detail }`（L35），
   `QuotaDetail` 定義在 `storage.rs` L635。
5. **Action ID 會變，有自動發現機制。** 寫死預設值
   `DEFAULT_MUSE_SUB_ACTION_ID = "40e0249e…"`（L23）；請求失敗時抓
   `https://muse.ai/` 首頁 HTML，找 `/_next/static/*.js`（最多 12 個），
   在 JS 裡搜 `fetchSubscriptionAction` 前方的 `createServerReference("<hex>", …)`
   取出新 ID（`discover_muse_sub_action_id` L411、`extract_muse_sub_action_id_from_script` L393），
   快取後重試一次（`fetch_account_status` L485）。
   （Karina 審計 2026-12-13 補入）發現抓取邊界寫死：只允許 muse.ai 同源 URL、
   回應大小上限、逾時、發現請求不帶 cookie（或只帶必要者）、抽出的 ID 做 hex
   長度/格式驗證後才可用；RSC 解析遞迴搜尋加深度/節點上限，防異常回應造成
   stack overflow / DoS。

### 1.2 最小抽取清單

| 項目 | 來源 | 行數估計 | 處理 |
|---|---|---|---|
| `muse_headers` | protocol_muse.rs L93–136 | ~45 | 抽取，UA 改為誠實標示或沿用（見 §1.4） |
| `auth_check` | L137–170 | ~35 | 抽取 |
| `format_muse_reset_epoch` | L171–199 | ~30 | 重寫（在地化文案） |
| `map_muse_subscription_value` | L200–350 | ~150 | 抽取簡化（只留 percent/reset/tier/topup） |
| `find_muse_sub_in_value` + `parse_muse_subscription_response` | L351–392 | ~45 | 抽取 |
| action ID 發現三函數 | L393–484 | ~95 | 抽取 |
| `fetch_account_status` | L485–532 | ~50 | 抽取，去 proxy 參數 |
| `QuotaDetail` / `MuseAccountStatus` 型別 | storage.rs L635 / L35 | ~30 | 重寫 |
| HTTP client 建立 | protocol_client.rs L121 起 | ~60 | 重寫（無 proxy、無快取池，單一 reqwest client） |
| 單元測試（RSC 解析、action ID 抽取） | protocol_muse.rs L4938 起 | ~80 | 抽取改寫，附 fixture |
| **合計** | | **~620** | |

不抽取：L533 之後全部（gateway creds、lease-vm、token、Noise 連線、protobuf、
串流回覆、approval、媒體收集、檔案上傳）約 4,800 行，一行不要。

### 1.3 脆弱點與失效模式

| 脆弱點 | 觸發情境 | 失效表現 | 因應 |
|---|---|---|---|
| Server Action ID 輪換 | Meta 重新部署前端（hash 變更） | 額度請求失敗 | 已有自動發現機制；驗證版須實測發現路徑真的能跑 |
| `fetchSubscriptionAction` 改名/改參數 | 前端重構 | 發現機制找不到 ID | 額度顯示「讀取失敗」，切號功能不受影響（降級而非崩潰） |
| RSC 回應結構變更 | Next.js 版本/資料模型變更 | 解析不到 `subscription.usage` | 解析器寫得寬容（遞迴搜尋、多種 key 命名）；附 fixture 測試，改版時快速修 |
| cookie 過期/被踢 | 長時間未用、Meta 風控 | `auth_check` 401/403 | UI 標示「需重新登入」，點進該帳號 WebView 重新登入即可 |
| Meta 加反自動化檢查 | header 指紋、請求頻率 | 403 / 挑戰頁 | 只在使用者手動刷新或切換時讀取，不背景輪詢；頻率天然低 |
| 帳號風控 | 同 IP 多帳號、異常行為 | 帳號被限制 | 只用低價值備用帳號驗證；主帳號/P0 永不放入（審計結論） |

關鍵設計原則：**額度是唯讀的加值顯示，永遠不能擋住切號主功能。**
任何額度讀取失敗都降級為「—」並標示原因，不重試轟炸、不背景常駐連線。

### 1.4 一個要 YU 決定的點：User-Agent / header 仿冒

叠号把請求偽裝成 macOS Chrome（`sec-ch-ua` 等）。我們有兩個選擇：
(a) 沿用仿冒 header，相容性最高但不誠實；
(b) 用誠實 UA（如 `winter-muse-switcher/0.1`），若 Meta 擋再議。
建議驗證版先用 (b) 實測——能通就用誠實的；不通再回來討論。這也是驗證項目之一。
（Karina 審計 2026-12-13 補入）誠實 UA 須整組一致：選 (b) 就不送仿 Chrome 的
`sec-ch-ua` 等 header，不一致的指紋反而更像自動化；兩條路選一條走到底。

---

## 2. 桌面 WebView 帳號隔離

### 2.1 Tauri 2 機制

每個帳號一個 UUID，WebView 建立時綁定專屬資料區：

- **macOS**：`WebviewBuilder::data_store_identifier(*uuid.as_bytes())`
  → WKWebsiteDataStore 以 UUID 隔離（需 macOS 14+；低於此版本 Tauri 會
  落回預設 store，必須偵測並拒絕啟動該帳號，見 §2.4）。
- **Windows**：`WebviewBuilder::data_directory(app_data/profiles/<uuid>)`
  → WebView2 user data folder 隔離。注意：同一 data directory 同時間
  只能被一個 WebView2 環境開啟，叠号用 semaphore + 重試處理
  「options in use」衝突（`resolve_or_create_windows_cookie_webview`,
  session_manager.rs L9580 起）。我們簡化：同一帳號同時只開一個 WebView，
  切換即銷毀/重建或 hide/show 二選一，驗證版先採最簡單的「同時只活一個」。

### 2.2 叠号現有實作對照

| 面向 | 叠号位置 | 我們的做法 |
|---|---|---|
| 主 WebView 綁定 | session_manager.rs L23835（macOS `data_store_identifier` + Safari UA）、L23842（Windows `data_directory`） | 同機制；UA 不仿冒 Safari，用預設或誠實 UA 實測登入流程 |
| Warm pool（多帳號常駐） | session_manager.rs 多處 | 不做。驗證版同時只活一個帳號 WebView，省記憶體也省複雜度；之後視需求加 |
| 導航白名單 | providers.rs L175–191（muse allowed_hosts，含 facebook/instagram/meta 全家桶）、`classify_top_level_url` | 收窄：只允許 `muse.ai`、登入必需的 `accounts.google.com` / `appleid.apple.com`
及實測確認必需的 meta host（列舉，不用 `*.meta.ai` 萬用子域——Karina 審計
2026-12-13 補入）；其餘外部連結丟系統瀏覽器。facebook/instagram 是否必需由
驗證版實測登入流程決定，測完把不需要的拿掉 |
| 初始化腳本注入 | session_manager.rs L23512 起（auto-approve watcher、login capture、net hook、protocol capture、時區偽裝） | 全部不注入。我們的 WebView 是「乾淨瀏覽器」，不攔截、不改寫頁面行為 |
| Google OAuth 外部處理 | `handle_external_google_oauth` | 驗證版先試 WebView 內直接登入；若 Google 擋 embedded WebView，再評估外部瀏覽器 + 回調流程（這是已知風險，見 §6） |
| macOS store 綁定驗證 | platform.rs L1118 `verify_desktop_profile_binding` | 抽取概念：啟動帳號前核對 store identifier，不符即阻止載入（防落入預設共享區） |

### 2.3 Cookie 讀取（額度用）

- **macOS**：objc2 直接存取 `WKWebsiteDataStore::dataStoreForIdentifier(uuid)`
  的 `httpCookieStore().getAllCookies`，依 domain/path/過期過濾後組 header
  （platform.rs L1497 `read_macos_cookies_for_url`，約 75 行）。
  優點：不需開 WebView 就能讀。
- **Windows**：必須有一個綁該 data_directory 的 WebView 實例，
  呼叫 `webview.cookies_for_url(url)`（session_manager.rs L9541，約 45 行）；
  帳號未開啟時要建隱藏 WebView 讀完再關（L9580 起，含衝突重試）。
  我們簡化：額度只在該帳號 WebView 開啟中（或剛切換過）時讀取，
  避免隱藏 WebView 的複雜度；代價是未開啟帳號的額度顯示上次快取值 + 時間戳。

Cookie 只存在記憶體、用完即棄，**不落地、不寫 log、不進任何檔案**（§5.1）。
（Karina 審計 2026-12-13 補入）外送邊界寫死：只送 muse.ai 本身的 cookie
（不送 google/apple/meta 其他域）、只送 Secure 且未過期者、cookie 值做
CRLF/header injection 清洗。HTTP client 顯式 `no_proxy`（reqwest 預設讀環境
變數 proxy，否則 cookie 可能經環境 proxy 外送）；重導向限制：跨 host 重導向
不得帶 cookie header，或直接禁重導向。

### 2.4 必須修的洞：popup 共享資料區

叠号的 `on_new_window` popup builder（session_manager.rs L23681 起）
**沒有設定 `data_store_identifier` / `data_directory`**，popup 視窗會落入
預設共享資料區。登入流程若走 popup（OAuth 常見），cookie 可能寫進共享區，
造成帳號間污染——這正是審計報告「未驗證事項」裡的 popup 繼承問題，
靜態閱讀確認：它沒有繼承，是直接沒設定。

我們的規則：**任何 WebView（含 popup）建立時必須綁定該帳號資料區，
綁不了就 Deny 開窗。** 驗證清單含 popup 登入後 cookie 落點檢查（§4.3）。
（Karina 審計 2026-12-13 補入）popup 若綁定開啟，同一套導航政策與「無 IPC」
必須套用到 popup，不只主 WebView。WebView 權限預設拒絕：下載、檔案上傳、
camera/mic/geolocation/通知權限請求一律 Deny——乾淨瀏覽器要寫明。

### 2.5 登入流程

1. 新增帳號 → 產生 UUID → 開 WebView 到 `https://muse.ai/`。
2. 使用者在 WebView 內完成 Meta/Google/Apple 登入（我們不碰密碼、不攔截表單）。
3. 登入態 cookie 落入該帳號專屬資料區，之後切換免重登。
4. 我們不提供 cookie 匯入/匯出功能（叠号有 `import_account_cookies` /
   `copy_account_cookie`，屬高風險面，丟棄）。

---

## 3. 抽核心清單（保留 / 重寫 / 丟棄）

### 3.1 模組表

| 模組 | 叠号行數 | 處置 | 我們估計 | 說明 |
|---|---:|---|---:|---|
| protocol_muse.rs（額度子集） | 5,326 | 抽取 ~440 行 | 620（含測試） | §1.2 |
| protocol_client.rs | 714 | 重寫 | 60 | 只需 reqwest client |
| platform.rs（cookie 讀取 + store 驗證） | 4,475 | 抽取概念 | 350 | mac cookie ~120、win cookie ~80、store 驗證 ~60、雜項 ~90 |
| session_manager.rs | 38,434 | 重寫 | 1,400 | 只留：帳號 CRUD、WebView 開/關/切換、導航政策、額度刷新調度 |
| storage.rs | 3,699 | 重寫 | 400 | 只存帳號清單（UUID、顯示名、建立時間、上次額度快取）；無憑證欄位 |
| providers.rs | 501 | 重寫 | 80 | Muse 單一 provider 常數 + 白名單 |
| lib.rs / main.rs（commands、視窗） | 3,243 | 重寫 | 500 | command 數量壓到 <10 個 |
| 前端 main.ts / styles.css / types.ts / i18n.ts | 34,668 | 重寫 | 2,800 | 側邊欄帳號列表 + 額度條 + 設定頁；TS ~1,800、CSS ~800、HTML ~200 |
| Tauri 設定 / capabilities / CI | — | 新寫 | 400 | §5.4、§4.2 |
| 測試（Rust + 前端） | — | 新寫 | 600 | RSC fixture、導航政策、儲存 |
| **合計** | | | **~7,200** | 對照一萬行目標，留 ~28% 緩衝 |

### 3.2 整批丟棄（不抽、不重寫）

protocol_hark / cue / dot / xiaodou（~11,000 行）、group_orchestrator +
group_transport（A2A，~2,300）、desktop_tools（computer use，2,109）、
browser_bridge + browser-extension（2,763+）、mcp_bridge（930）、
im_channel（2,266）、note_agent（392）、sync_bundle + self_hosted_sync +
relay-worker + sync-server（同步，~3,600+）、proxy_bridge + singbox_*
（代理池，~4,200）、updater（1,126）、site_adapters（768）、
plugins/account-session（行動端，~8,000）、community.json 遠端內容。
連帶移除依賴：snow、tokio-tungstenite、aes-gcm、pbkdf2、xcap、enigo、
arboard、qrcode、tauri-plugin-global-shortcut 等。

---

## 4. 驗證版範圍

### 4.1 只驗證兩件事

**V1 額度讀得到**：登入一個低價值備用帳號後，程式能讀出
percentUsed / resetsAt / tier，且與 muse.ai 網頁顯示一致；
action ID 自動發現路徑至少觸發驗證一次（可故意寫錯預設 ID 測試）。

**V2 隔離真的分開**：兩個備用帳號分別登入，來回切換不串號；
重啟程式後登入態保留；popup 登入的 cookie 落在正確資料區；
刪除帳號後其資料區被清除（Windows 刪 profile 目錄；
macOS 呼叫 WKWebsiteDataStore 移除 API）。

驗證版**不做**：多帳號常駐、背景刷新、通知、托盤、快捷鍵、打包簽名、
自動更新、Android。UI 粗糙可接受，功能正確性優先。

### 4.2 實作步驟（預算內）

1. Tauri 2 骨架 + capabilities 最小權限 + CI（GitHub Actions 建 Windows/macOS
   未簽名 artifact，pin action SHA）。（~0.4%）
2. 帳號清單儲存 + 新增/刪除/切換 + WebView 綁定與導航白名單 + popup 綁定。
   （~0.6%）
3. Cookie 讀取（雙平台）+ 額度模組抽取 + 顯示。（~0.6%）
4. 測試 + YU 實機回報修正一輪。（~0.4%）

本機（Linux VM）只能做 `cargo check` 等級驗證與單元測試；
WebView 行為一律以 CI artifact + YU 實機為準，不假裝驗證過。

### 4.3 YU 實機驗證清單

前置：兩個低價值備用 Muse 帳號（非主帳號、非 Karina/Winter 工作帳號、
無付款方式為佳）；Windows 或 Mac 至少一台，兩台都有最好。

- [ ] 安裝 CI artifact（未簽名，Windows SmartScreen / macOS Gatekeeper 需手動放行——僅驗證期如此）
- [ ] 新增帳號 A，WebView 內登入成功（記錄登入方式：Meta/Google/Apple、是否走 popup）
- [ ] 新增帳號 B 登入，確認 A、B 顯示的是不同帳號
- [ ] A↔B 來回切換 3 次，無串號、無需重登
- [ ] 關閉程式重開，A、B 登入態保留
- [ ] 兩帳號額度數字與 muse.ai 網頁顯示對照一致（百分比同值、重置時間同值；
      註明讀取時間差容許，避免假性不一致——Karina 審計 2026-12-13 補入）
- [ ] popup 登入 cookie 落點間接證明：popup 登入後登出 A 不影響 B + 重啟保留
      （Karina 審計 2026-12-13 補入）；只測了一個平台時，另一平台標「未驗證」，
      不得算通過
- [ ] 登出 A 後，B 不受影響；A 額度顯示「需重新登入」
- [ ] 刪除帳號 B，確認其資料消失（重加 B 需重新登入）
- [ ] 全程無異常登入警告/帳號限制通知（有則立即停，記錄原文）

### 4.4 停損條件（任一成立即停，回到 YU 決策）

1. 額度 Server Action 在備用帳號上讀不到，且自動發現也失敗，
   排查超過預算（驗證階段總耗 >2.5% 週額度）。
2. 登入流程在 WebView 內走不通（Google 擋 embedded、popup cookie 落共享區修不好），
   需要外部瀏覽器 OAuth 等大改。
3. 任一平台隔離失效（串號、cookie 污染）且非小修可解。
4. 備用帳號出現風控警告/限制。
5. macOS 版本 <14 且無替代隔離方案（若 YU 的 Mac 較舊）。

（Karina 審計 2026-12-13 補入）停損量測定義：
- 預算停損寫死：驗證總耗 >2.5% 週額度即停（計 Winter 實作額度；Karina review
  另計並註明），不以「快好了」延長；批准的是「上限 2.5% 的驗證」，不是「2% 保證做完」。
- Google 登入擋 embedded 驗證第一天就測（時序要求），擋住即觸發停損 2，
  不先做完其他部分才發現。
- 隔離通過 = §4.3 清單全勾；單平台通過不代表另一平台通過。
- 風控停損擴大：captcha/checkpoint/異常登入警告都算，不只正式限制通知；
  觸發後不換帳號重試，直接報 YU。
- 停損後決策權在 YU：不自動轉向外部瀏覽器 OAuth 或 Chrome profile 方案，
  停下來彙報再拍板。

停損後備案：Chrome profile 零建置方案（審計報告替代方向），repo 保留設計與驗證紀錄。

---

## 5. 安全設計（對照審計高風險項）

| 審計項 | 叠号問題 | 我們的設計 |
|---|---|---|
| H1 更新無簽名、hash 同源 | 同一 release manifest 給 URL+hash，缺 hash 跳過驗證 | **無自動更新。** 新版由 YU 手動從 repo 下載 CI artifact / release，核對 SHA-256（公布在 repo 內）。誠實標示（Karina 審計 2026-12-13 補入）：
SHA-256 與 artifact 同在 GitHub，同一帳號被攻陷時兩者一起失守——這只防傳輸
損壞，不防帳號攻陷，自建自用可接受，不寫成已解決。未來若做更新，必須用
Tauri updater 簽名金鑰且金鑰由 YU 保管 |
| H2 安裝包未簽名 | macOS/Windows/iOS 皆未簽名公證 | 誠實標示未簽名；自建自用、原始碼在私人 repo 可稽核。簽名憑證是付費+YU 身分事項，不在驗證範圍，正式分發前再決策 |
| H3 憑證明文落地 | accounts.json 明文含同步口令、token、API key、代理帳密 | **我們沒有憑證要存。** 儲存檔只有 UUID、顯示名、額度快取；cookie 只在 WebView 資料區（OS 保護）與記憶體。儲存檔仍設 600 權限（Unix）/ ACL（Windows），原子寫入 |
| H4 全域 auto-approve | 一個開關管全部帳號、可選「始終允許」 | 功能不存在。我們不代操作帳號、不送訊息、不核准任何事 |
| H5 computer use 過寬 | 截圖/讀檔/剪貼簿免核准 | 功能不存在。無截圖、無桌面控制依賴（xcap/enigo 不引入） |
| H6 瀏覽器擴充進真實 profile | debugger + 全站權限 | 功能不存在。不碰使用者瀏覽器 |
| H7 A2A 跨帳號驅動 | 一帳號輸出驅動其他帳號 | 功能不存在。帳號間零通訊、零共享狀態 |
| H8 sing-box 下載無校驗 | 上游 binary 直接打包 | 無 sidecar、無代理、無任何執行期下載。所有依賴經 Cargo.lock 鎖定、crates.io checksum |
| 中：同步口令太短/官方 relay | 4 字元下限、cookie 進同步包 | 無同步功能。資料只在本機 |
| 中：custom provider wildcard | 自訂站點全域 host 權限 | 無 custom provider，Muse only，白名單寫死且收窄（§2.2） |
| 中：community.json 遠端改連結 | 遠端內容注入 UI | 無遠端內容。UI 全部本地打包，CSP 嚴格、無 remote script |
| 中：測試含真實代理帳密 | secret hygiene 差 | 測試 fixture 只用合成資料；CI 加 secret scanning（GitHub 內建） |
| 中：Actions 浮動 tag、release 可覆寫 | 供應鏈 | Actions pin SHA；release 不覆寫、附 SHA-256 清單 |

### 5.1 憑證與資料最小化

- 不存密碼、不存 token、不存 cookie 副本。唯一敏感資產是 WebView 資料區本身，
  靠 OS 帳號隔離保護；刪除帳號 = 刪除資料區。
- Log 不記錄 cookie、header、額度原始回應；錯誤訊息去敏。
- 額度請求只送往 `https://muse.ai`，無任何第三方端點、無遙測。
- （Karina 審計 2026-12-13 補入，P0）儲存檔 UUID 路徑穿越防護：storage.json 被
  改壞或竄改時，UUID 欄位若含 `../`，刪除帳號可能刪到 profiles/ 以外。載入時
  嚴格 parse UUID（失敗即拒絕該帳號）、profile 路徑 canonicalize 後必須落在
  profiles/ 底下、拒絕 symlink、刪除前再驗一次。
- （Karina 審計 2026-12-13 補入，P1）刪除資料區完成驗證：macOS
  WKWebsiteDataStore 移除是 async、Windows 目錄可能被 WebView2 鎖住；刪除流程
  先關該帳號 WebView、等移除完成並驗證（重加需重登），失敗明確報錯而非假裝
  刪掉。storage 原子寫入的 temp 檔權限也要 600（Unix）。

### 5.2 最小權限

- Tauri capabilities 只給 manager WebView，command <10 個
  （list/add/remove/rename account、switch、refresh quota、open external）。
- 帳號 WebView 無 Tauri IPC 權限（remote URL 天然隔離，capabilities 不涵蓋）。
- 不申請通知、托盤、快捷鍵、全域檔案存取等權限。
- （Karina 審計 2026-12-13 補入，P0）Quota label / 顯示名 XSS→IPC 防護：額度
  回應的 `*Label` 字串與帳號顯示名都是不可信輸入，manager WebView 握有 IPC
  command；前端全程 textContent/跳脫（禁用 innerHTML 渲染 label）、CSP 禁
  inline script、顯示名長度與字元限制，測試加一條惡意 label fixture。
- （Karina 審計 2026-12-13 補入，P0）open external 指令驗證：白名單外連結丟
  系統瀏覽器時，command 只接受 http/https scheme，拒 file:/自訂 protocol，
  否則網頁內容可藉此喚起本機程式。

### 5.3 網路邊界

- 程式自身發出的請求只有兩種：`POST /api/auth/check`、Server Action 額度請求
  （及失敗時抓首頁 JS 做 action ID 發現）。全部 HTTPS、只到 muse.ai。
- WebView 導航白名單外連結一律丟系統瀏覽器，不在帳號資料區內開啟。

### 5.4 供應鏈

- Cargo.lock 入庫；依賴只留 tauri、serde、serde_json、tokio、reqwest、url、uuid
  （macOS 加 objc2 系列）。`cargo audit` 納入 CI。
- GitHub Actions pin commit SHA；CI 只建 artifact，不自動 release。
- （Karina 審計 2026-12-13 補入）共用帳號存取限單 repo 已驗證；
  再加 Actions 權限 read-only、不使用 pull_request_target、branch 保護或至少
  main 直推紀錄可稽核。

### 5.5 帳號風險邊界

- 驗證與日常使用只放低價值備用帳號；主 Meta/P0、Karina、Winter 工作帳號不放入。
- 額度讀取低頻（手動/切換時），不背景輪詢，降低風控訊號。

### 5.6 授權合規

- repo 保留叠号 LICENSE（Apache-2.0）與 NOTICE，抽取檔案頭註明來源與修改。
- 私人 repo 期間亦照此辦理，日後公開不需補救。

---

## 6. 後續階段成本與風險

### 6.1 成本估計（週額度百分比，±50%）

| 階段 | 內容 | 估計 |
|---|---|---:|
| 驗證版（本文件） | §4.2 | 順利 ~2%，硬上限 2.5%（Karina 審計 2026-12-13：無 contingency，正常摩擦 3–4%；到上限未過 V1/V2 即停報 YU） |
| 桌面 MVP | 多帳號列表完善、額度快取/時間戳、刪除資料區、錯誤狀態、基本美化 | 3–6% |
| 桌面打磨 | warm pool（可選）、托盤、打包流程、雙平台實機修正輪次 | 2–7% |
| 桌面合計 | 僅作量級參考，V1/V2 過關後用實測速度重估再批 MVP（Karina 審計 2026-12-13 補入；刪除資料區/錯誤狀態與驗證版重疊計價、warm pool 為可選項不進基本盤） | **7–15%** |
| Android（之後） | WebView profile 隔離、簽名、裝置差異 | +5–10% |
| 維護（年） | Meta 改版修復、依賴更新 | 不可預估，單次 0.5–2% |

### 6.2 風險清單

1. **Meta 改協議（最高）**：Server Action 改名/參數/回應結構變更 → 額度失效。
   緩解：降級設計 + fixture 測試 + 自動發現；切號主功能不受影響。
2. **Google 登入擋 embedded WebView**：若備用帳號只能 Google 登入且被擋，
   需外部瀏覽器 OAuth 流程，成本與複雜度跳升。驗證版第一天就測。
3. **Windows WebView2 資料目錄鎖定**：同目錄多實例衝突、程式異常結束後鎖殘留。
   緩解：單活 WebView 設計 + 啟動時清理。
4. **macOS <14**：無 data_store_identifier，隔離退化。驗證前先確認 YU 的 macOS 版本。
5. **帳號風控**：多帳號同 IP + 非官方客戶端。緩解：低價值帳號、低頻請求、
   誠實 UA 優先；出現警告立即停損。
6. **未簽名安裝摩擦**：SmartScreen/Gatekeeper 警告。驗證期可接受；
   長期自用可考慮自簽憑證，公開分發才需要付費簽名。
7. **上游分歧**：我們抽核心後與叠号脫鉤，上游修復不自動流入；
   但我們丟棄了 90% 功能面，維護面同步縮小。

---

## 附錄：關鍵來源索引

- 額度：`src-tauri/src/protocol_muse.rs` L21–532；測試 L4938 起
- Cookie 讀取：`src-tauri/src/platform.rs` L1497 起（macOS）、
  `src-tauri/src/session_manager.rs` L9541 起（Windows）、L13108 起（分派）
- WebView 綁定：`session_manager.rs` L23835/L23842；popup 缺綁定 L23681 起
- Store 驗證：`platform.rs` L1118 起
- Provider 白名單：`src-tauri/src/providers.rs` L158–191
- 儲存：`src-tauri/src/storage.rs` L635（QuotaDetail）、L2818 起（原子寫入）
- 依賴：`src-tauri/Cargo.toml`（tauri =2.12.6、reqwest 0.13 native-tls）
