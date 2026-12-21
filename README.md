# TVBOX助手（Rust 重写版）

用 Rust 重写的 TVBOX 助手，提供命令行与图形界面两个可执行文件，支持线路配置解密、Jar 下载、本地包生成、Token 刷新、局域网 TVBox 设备发现与推送。GUI 为单文件可执行程序（约 29 MB），无需安装 Node.js 或 Electron。

## 优化亮点

| 方向 | 优化内容 |
|---|---|
| 交付体积 | 原版 Electron 应用 157 MB EXE / 289 MB 目录 → CLI 13.4 MB、GUI 29.4 MB 单文件，无需 Chromium / Node 运行时 |
| 并发控制 | 下载默认并发 32、局域网扫描默认并发 48，`Semaphore` 限流 + `JoinSet` 收集，保留“部分成功”语义 |
| 流式 I/O | 下载分块写盘，上传使用流式 multipart；零 `unsafe` |
| 网络健壮性 | 连接超时 15s / 读超时 30s；传输类错误自动重试 3 次；自动跟随 Windows 系统代理及 `HTTP(S)_PROXY` 环境变量，回环与局域网地址保持直连 |
| 正则处理 | 仅使用线性 `regex` 引擎，避免回溯；`LinkPlan` 单次扫描结果复用于解密与链接替换 |
| 依赖与内存 | 单二进制交付，`rustls` 无需系统 OpenSSL，`Cargo.lock` 锁定依赖；类型化 `Result` 错误处理 |
| 本地包输出 | 在 exe 同级目录创建 `tvbox\`（不可写时回退桌面）；同名文件夹自动追加 `_2`、`_3`；JSON5 解析失败时自动修补回退 |
| 界面体验 | egui 浅色卡片风格，蓝/绿按钮层级与状态胶囊；后台任务经 Tokio + `mpsc` 回传，UI 不阻塞 |

## 功能

- GUI：线路地址输入、一键解密、复制结果、下载 Jar、下载本地包、配置管理（Token / 壁纸 / 多线路 / 更新提醒）、Token 刷新、设备扫描与推送、仓库/线路推送。
- CLI：`ua`、`hash`、`update`、`download-jar`、`token`、`scan-ips`、`push`、`action`、`config-get`、`config-clear`。

## 项目结构

| 路径 | 说明 |
|---|---|
| `src/crypto.rs` | Base64 前缀处理、AES-128-CBC 信封解密 |
| `src/extract.rs` | URL/资源抽取、链接替换、注释剥离、拼音命名、`LinkPlan` |
| `src/download.rs` | 流式下载、重试、有界并发、系统代理识别 |
| `src/bundle.rs` | 配置解密、本地包生成、JSON5 解析/回退、token/壁纸注入、SHA-256 提醒 |
| `src/discover.rs` | 网卡枚举与局域网设备发现 |
| `src/upload.rs` | TVBox HTTP API：目录管理、multipart 上传、action 推送 |
| `src/config.rs` | 本地 JSON 配置存储 |
| `src/main.rs` | CLI 入口 |
| `src/bin/gui.rs` | egui/eframe 图形界面 |
| `bench/`、`examples/bench.rs` | 性能微基准 |

## 性能对比

测试环境：Windows x64，Node v24.24.0 / rustc 1.95.0 release；输入为 200 条链接的合成配置（约 1.15 MB）。

| 指标 | 原版 JavaScript | Rust 版 |
|---|---:|---:|
| SHA-256（1.15 MB × 200） | 167.66 ms | 98.72 ms |
| 交付体积 | 157 MB EXE / 289 MB 目录 | CLI 13.4 MB / GUI 29.4 MB |
| 下载 / 扫描并发 | 无界 Promise | 有界 32 / 48 |
| 错误处理 | `"error"` 字符串 | 类型化 `Result` |

> 数据来自核心 CPU 微基准（`bench/bench.js` 与 `examples/bench.rs`），非完整 GUI 端到端基准。

## 构建与运行

```powershell
cargo build --release --bin tvbox_helper
cargo build --release --bin tvbox_helper_gui
cargo test

# 图形界面
.\target\release\tvbox_helper_gui.exe

# 常用 CLI
.\target\release\tvbox_helper.exe ua <线路URL>
.\target\release\tvbox_helper.exe update <线路URL> ["线路名称"] --concurrency 32
.\target\release\tvbox_helper.exe download-jar <线路URL>
.\target\release\tvbox_helper.exe scan-ips
.\target\release\tvbox_helper.exe push <设备IP或 http://设备IP:9978>
```

本地包默认输出到 exe 同级目录：`<exe目录>\tvbox\<线路名>\`（同名自动 `_2`、`_3`）。
## 相关链接

- 作者博客：[随缘录](https://www.suiyuanlu.cn/)
- 作者 GitHub：[jinian123H](https://github.com/jinian123H)
- 同作者项目：[TVBOX 助手（Rust 重写版）](https://github.com/jinian123H/tvbox-helper-rs)
- 站内相关：[抖音无水印解析在线工具](https://www.suiyuanlu.cn/douyintool.html) · [Typecho 抖音解析插件](https://www.suiyuanlu.cn/douyinparse-plugin.html)


## 说明

- 面向 Windows 桌面使用；未包含原版 `electron-updater` 自动更新安装流程。
- 未连接真实 TVBox 设备做端到端推送测试，设备接口按主进程源码实现。
