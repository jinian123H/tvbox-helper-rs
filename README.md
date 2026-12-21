# TVBOX助手 逆向分析与 Rust 重写

目标：`E:\jinian\Desktop\TVBOX助手-win-1.9.9\TVBOX助手.exe`（v1.9.9）。

## 1. 目标画像（REA 静态证据）

- EXE SHA-256：`702055423992C884D328F9692EFA0E7E1B5764D64AE7309D9AFDEE302C2B4B8E`，157,692,416 字节。
- 同目录含 `ffmpeg.dll`、`libEGL.dll`、`libGLESv2.dll`、`resources.pak`、`v8_context_snapshot.bin`，判定为 **Electron + Vue 3 + Element Plus** 桌面应用。
- 业务代码在 `resources/app.asar`：SHA-256 `03d18393406cbe7d108a165d858f8ecac9202fed589044baa9a66e1c90411b37`，55,433,714 字节，10,352 个清单节点 / 9,867 个文件。
- 关键文件（asar 内路径）：
  - `package.json`：`tvbox-config@1.9.9`，依赖 `axios`、`electron-store`、`json5`、`pinyin-pro`、`strip-comments`、`jszip`、`element-plus`、`electron-updater`。
  - `out/main/index.js`：27,920 字节，全部核心后端逻辑。
  - `out/preload/index.js`：2,369 字节，12 个 IPC 通道 + 3 个 store 通道。
  - `out/renderer/assets/index-d8bce1f7.js`：861,657 字节，Vue 组件与界面逻辑。

分析由 REA MCP 完成：`inspect_artifact`（app.asar 清单）、`inspect_analysis_view`（目录与文件定位）、`extract_artifact`（提取 4 个关键文件），随后对 JS 源码做静态阅读。

## 2. 核心模块与交互流程

```text
用户操作 (Vue 渲染层)
  │  window.api.* / window.store.* / window.updateIpc.*
  ▼
preload (contextBridge)
  │  ipcRenderer.invoke / on
  ▼
Electron 主进程 out/main/index.js
  ├─ ua/解密 ──► HTTP(okhttp/3.15) ──► Base64/AES 解码
  ├─ URL 抽取 ─► jarRegex / linkRegex / drpyRegex / wallpaperRegex / jsonerrRegex / tokenRegex
  ├─ 本地包 ───► 并发下载 + JSON5 解析/修复 + token/壁纸注入 + 桌面目录写入
  ├─ 更新提醒 ─► SHA-256(去注释后的配置) 与 electron-store 中 hash 比较
  ├─ 设备发现 ─► 192.168.x.1..255:9978 TCP 探测
  ├─ 设备推送 ─► /newFolder /delFolder /file/ /upload /action
  └─ 自动更新 ─► electron-updater
```

命令与数据流：

| 模块 | 触发 | 主进程实现 | 输出/副作用 |
|---|---|---|---|
| 线路列表 | `onMounted` | `getJson` 请求 `https://jihulab.com/ligeya/tvbox/-/raw/main/M.json` | `urls` 写入 `localStorage`，仅当返回数组长度 ≥ 10 |
| 一键解密 | `crawl` | `ua(url)` → `stripComments` → `lib.parse` (JSON5) | 展示格式化 JSON |
| 下载 Jar | `getJar` | `ua` → jarRegex → `downloadFile` | 桌面保存 jar |
| 下载本地包 | `downLocal` | `updateFiles` 全流程 | `~/Desktop/tvbox/<jsonName>/` 下的 JSON、`lib/`、配置地址、失败列表、可选 `L.json` |
| Token 刷新 | `tokenRefresh` | POST `auth.aliyundrive.com/v2/account/token` | 新 refresh_token，需点“保存配置”生效 |
| 线路更新提醒 | `lineUpdateTip` | `getHashToWeb` 比较存储 hash | ElNotification |
| 局域网发现 | `pushDialog` | 254 个 TCP 连接，1s 超时 | 可用 `http://ip:9978` 列表 |
| 推送本地包 | `pushLocal` | 递归建/删目录 + multipart 上传 | 设备根目录 `tvbox/` |
| 推送仓库/线路 | `pushStore` | 先 `/action` pushStore，再 `/action` api | 设备端配置 |

## 3. 关键算法与数据结构

### 3.1 双层解码（`ua`）
1. GET，Header `User-Agent: okhttp/3.15`。
2. 若匹配 `/[A-Za-z0]{8}\*\*/`，丢弃前缀，对剩余部分做 Base64 → UTF-8。
3. 若结果以 `2423`（即 `$#` 的 hex）开头，执行 `decryptAesBCB`。

AES 信封布局（hex 字符串）：
```text
hex("$#") | hex(password) | hex("#$") | hex(ciphertext) | 26 hex chars of round text
```
- 从首个 `2324`（`#$`）处切分密码段；末 26 字符解出轮次字符串。
- `key = password.padEnd(16, "0")`，`iv = round.padEnd(16, "0")`，算法 AES-128-CBC + PKCS#7。

### 3.2 URL 抽取正则
- `jarRegex`：带 `spider` 前缀后顾，抓取 `img+http(s)://…` 或 `./…` 的 jar。
- `linkRegex`：排除 `spider` 值与 `tok` 开头文件名，匹配扩展名 `json|js|py|jar|txt|m3u`，支持 `?query` 与 `./` 相对路径解析。
- `drpyRegex`：重写 `import` 依赖为裸文件名并下载依赖，失败时回退两个固定镜像。
- `wallpaperRegex` / `jsonerrRegex` / `tokenRegex`：JSON5 解析失败后的文本修补。

### 3.3 配置数据结构
```ts
{ token: string, wallpaper: string, isLines: boolean,
  lineTip: { name, url, hash } , tvboxFolderName: "tvbox" }
```
`L.json` 为 `{ urls: [{url, name}] }`，按 `url` 去重；本地包目录名为线路名转拼音（去 emoji/应用/线路等噪声），“饭太硬”有硬编码别名 `fty`。

## 4. 原实现的性能与可靠性瓶颈

1. **运行时重量**：Electron + Chromium，EXE 157 MB，整目录约 289 MB，app.asar 55 MB / 9,867 文件；GUI 启动需要初始化 Chromium 与 Vue/Element Plus。
2. **无界并发**：`Promise.allSettled(urls.map(downloadFile))` 对整份配置的全部 URL 同时发起请求；局域网扫描同时打开 254 个 TCP socket（各 1s 超时）。线路较多时易耗尽文件句柄/连接池，且无背压。
3. **重复扫描与 O(n²) 去重**：URL 抽取后又在 `replace` 中再跑一次带后顾断言的正则；`L.json` 用 `acc.some(item => item.url === cur.url)` 去重，链接去重也用线性查找。
4. **同步阻塞**：`TvBoxUploader.uploadFolderToTvBox` 在 async 函数内使用 `readdirSync`/`statSync`，大目录会阻塞事件循环。
5. **错误处理弱**：多数 `catch` 只 `console.error` 并返回 `"error"` 字符串或空值；流下载失败不重试；调用方无法区分错误类别。
6. **依赖面大**：8 个 npm 运行时依赖 + Electron/Chromium 传递依赖，更新与漏洞面较大。

## 5. Rust 实现

项目位置：`tvbox-helper-rs/`（约 2,000 行 Rust，提供 CLI 与 GUI 两个二进制）。

| 文件 | 职责 |
|---|---|
| `src/crypto.rs` | Base64 前缀移除、AES-128-CBC 信封解密，类型化 `DecodeError` |
| `src/extract.rs` | 五类正则抽取/修补、相对 URL 解析、注释剥离、拼音命名、`LinkPlan` 单次扫描复用 |
| `src/download.rs` | 流式下载、重试语义、Tokio `JoinSet` + `Semaphore` 有界并发；自动识别 Windows 系统代理（注册表 `ProxyEnable/ProxyServer`）与环境变量代理，回环/局域网地址保持直连 |
| `src/bundle.rs` | `ua`、`updateFiles`、JSON5 解析/回退、token/壁纸注入、`L.json`、SHA-256 提醒 |
| `src/discover.rs` | 网卡枚举、254 主机探测（有界并发） |
| `src/upload.rs` | TVBox HTTP API：建/删目录、multipart 上传、action 推送 |
| `src/config.rs` | 本地 JSON 配置存储，字段与 electron-store 对齐 |
| `src/main.rs` | CLI，覆盖主进程全部对外能力 |
| `src/bin/gui.rs` | egui/eframe 图形界面，复刻原 Electron 界面交互 |

### 针对性优化
- **模块划分**：按“解码 / 抽取 / 下载 / 打包 / 发现 / 推送”拆分库模块，CLI 与 GUI 共用同一套库；GUI 只负责交互与异步任务调度。
- **错误处理**：库 API 一律返回 `Result`，`DecodeError` 为枚举；CLI 统一非零退出码；不再用 `"error"` 字符串传递失败。
- **并发**：下载默认上限 32、扫描默认上限 48，通过 `Semaphore` 控制；用 `JoinSet` 收集结果，保留“部分成功”语义。
- **网络健壮性**：HTTP 客户端使用连接超时 15s + 读超时 30s（而非总时长超时），`ua` 对传输类错误重试 3 次；优先读取 `HTTP(S)_PROXY` 环境变量，未设置时自动跟随 Windows 系统代理（如 Clash 开启“系统代理”即生效）。
- **内存安全与零 unsafe**：下载使用分块写盘，上传使用 `tokio::fs::File` 作为 multipart 流；无 `unsafe`。
- **依赖管理**：`Cargo.lock` 固定版本；TLS 使用 `rustls`（不依赖系统 OpenSSL）；正则只用线性 `regex`。
- **行为保真**：保留原程序的相对路径解析、`tok` 排除、JSON5 失败回退、`fty` 特例、`L.json` 顺序与去重、token API 列表等既有行为。

> 主动修正的一处性能回归：最初用 `fancy-regex` 精确复刻可变长后顾断言，微基准耗时 1432.66 ms；改为 `regex` 线性匹配 + 手工上下文校验 + `LinkPlan` 复用后降至 144.04 ms（约 10 倍）。

## 6. 优化前后对比

测试机：Windows x64，Node v24.24.0 / rustc 1.95.0 release 构建。
微基准脚本：`bench/bench.js`（原 JS 正则与 crypto 实现）与 `examples/bench.rs`（Rust 实现），输入为 200 条链接的合成配置（约 1.15 MB）。

| 指标 | 原 JS (Electron/Node) | Rust（最终） | 说明 |
|---|---:|---:|---|
| URL 抽取+替换 ×1000 | 72.74 ms | 144.04 ms | Rust 手工模拟后顾断言；比第一轮 Rust 的 1432.66 ms 快约 10× |
| SHA-256 (1.15 MB ×200) | 167.66 ms | 98.72 ms | Rust 约快 1.7× |
| 下载/扫描并发 | 无界 Promise | 有界 32 / 48 | 避免 fd 耗尽，保留部分成功语义 |
| 交付体积 | 157 MB EXE / 289 MB 目录 / 55 MB asar | CLI 13.96 MB；GUI 30.74 MB | 均为单文件，无需 Node/Electron 运行时 |
| 依赖 | 8 个 npm 运行时依赖 + Electron | Cargo.lock 固定，rustls | 单一静态链接二进制 |
| 错误处理 | 字符串 `"error"` / 吞异常 | 类型化 `Result` | 可区分解码、网络、IO 错误 |

> 说明：上表是核心 CPU 微基准，不是完整 GUI 应用的端到端基准。Rust 版已提供 egui 图形界面，但 electron-updater 的自动更新安装器流程未复刻；启动时间只做定性对比（不再加载 Chromium）。

## 7. 构建、测试与使用

```powershell
# 构建与测试
cargo build --manifest-path tvbox-helper-rs\Cargo.toml --release --bin tvbox_helper
cargo build --manifest-path tvbox-helper-rs\Cargo.toml --release --bin tvbox_helper_gui
cargo test  --manifest-path tvbox-helper-rs\Cargo.toml

# 图形界面（release 二进制在 tvbox-helper-rs\target\release\）
tvbox_helper_gui.exe

# 常用命令
tvbox_helper.exe ua <线路URL>
tvbox_helper.exe hash <线路URL>
tvbox_helper.exe update <线路URL> ["线路名称"] --concurrency 32
tvbox_helper.exe download-jar <线路URL>
tvbox_helper.exe token <refresh_token>
tvbox_helper.exe scan-ips
tvbox_helper.exe push <设备IP或 http://设备IP:9978>
tvbox_helper.exe action <设备IP> '{"do":"pushStore","name":"x","url":"clan://localhost/tvbox/x/x.json"}'
tvbox_helper.exe config-get
tvbox_helper.exe config-clear
```

验证结果：`cargo test` 14 项全部通过；CLI 的 `--help`、`config-get`、`update --help` 冒烟通过；GUI 二进制编译通过。`official.json` 实测：开启系统代理后 `ua` 5/5 成功（约 0.9s/次），`update` 生成合法 JSON（160 个站点、spider 保留 `;md5;` 后缀、lib 下载 18 个文件）。

GUI 功能对照：手动输入线路地址与名称、一键解密、复制内容、下载 Jar、下载本地包、配置抽屉（Token/壁纸/线路更新提醒手动填写/多线路/清空/保存）、Token 刷新、设备扫描与推送、仓库/线路推送。异步任务通过 Tokio + `mpsc` 回传结果，UI 不阻塞。中文字体优先加载 `C:\Windows\Fonts\msyh.ttf`，回退 `simhei.ttf`。

简化调整（相对原版）：已移除远程线路列表拉取（`M.json`）及线路联想、线路下拉选择功能，改为纯手动输入线路地址；“线路更新提醒”的名称和地址也改为手动填写。同时移除了“主页”“QQ频道”入口。

保存位置（便携模式）：“下载本地包”会在 **exe 所在目录** 下自动创建 `tvbox\`（例如把 exe 复制到 `D:\` 运行，则生成 `D:\tvbox\`）；若 exe 所在目录不可写则回退到系统桌面。文件夹名沿用“名称”输入框（转拼音）或线路 URL 文件名；同名文件夹已存在时自动追加 `_2`、`_3`，避免覆盖旧数据。

界面美化：参考《APP UI 设计风格手册》中的「原生极简 Native Minimal」与「模块卡片 Bento Dashboard」方向，主界面改为浅灰背景（`#F3F5F9`）+ 白色圆角卡片 + 蓝色主按钮（`#2563EB`）+ 绿色下载按钮（`#16A34A`）+ 状态胶囊，统一 8px 控件圆角、14px 卡片圆角、细分隔边框与留白层级；配置/推送弹窗复用同一套输入框、按钮和标题样式。

## 8. 已知边界

- 原程序的 **electron-updater 自动更新安装流程未重写**；图形界面已用 egui 复刻，但视觉风格与原 Element Plus 界面不完全一致。CLI 仍保留，便于脚本调用。
- 未连接真实 TVBox 设备做端到端推送验证；设备 API 依据主进程源码实现。
- 拼音使用 `pinyin` crate 逐字转换，与原 `pinyin-pro` 在少数多音字/词组上可能不同；这只影响本地目录名。
- 原程序的部分既有行为（相对链接失败仍被写成 `./lib/...`、`L.json` 的 O(n²) 去重语义）被刻意保留以保证兼容；如需修复可作为独立的行为变更。
