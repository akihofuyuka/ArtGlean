<div align="center">

<img src="src-tauri/icons/icon.png" width="120" alt="ArtGlean Logo" />

<h1>ArtGlean</h1>

<p>
  <img src="https://img.shields.io/badge/Platform-Windows%20%7C%20Android-3B67C7?style=flat" alt="Platform: Windows | Android" />
  <img src="https://img.shields.io/badge/Tauri-2-24C8D8?style=flat&logo=tauri&logoColor=white" alt="Tauri 2" />
  <img src="https://img.shields.io/badge/Rust-Stable-CE412B?style=flat&logo=rust&logoColor=white" alt="Rust" />
  <img src="https://img.shields.io/badge/Vue-3-42B883?style=flat&logo=vuedotjs&logoColor=white" alt="Vue 3" />
</p>

<p>
  <a href="./LICENSE"><img src="https://img.shields.io/github/license/akihofuyuka/ArtGlean?style=flat&color=718E78" alt="License" /></a>
  <a href="https://github.com/akihofuyuka/ArtGlean/releases"><img src="https://img.shields.io/github/v/release/akihofuyuka/ArtGlean?style=flat&color=E0A454" alt="Release" /></a>
  <a href="https://github.com/akihofuyuka/ArtGlean/stargazers"><img src="https://img.shields.io/github/stars/akihofuyuka/ArtGlean?style=flat&color=555F73" alt="Stars" /></a>
</p>

<p>
  专为 <strong>B 站</strong> 与 <strong>X (Twitter)</strong> 打造的跨平台画师刷图与原图收集工具。<br />
  过滤杂乱动态，按需挑图存无损原图；纯本地运行，零后端服务器。
</p>

<p>
  <a href="#功能特点">功能特点</a>
  &nbsp;·&nbsp;
  <a href="#界面预览">界面预览</a>
  &nbsp;·&nbsp;
  <a href="#快速上手">快速上手</a>
  &nbsp;·&nbsp;
  <a href="#开发与构建">开发与构建</a>
  &nbsp;·&nbsp;
  <a href="#致谢">致谢</a>
</p>

</div>

---

## 功能特点

- **双平台画师管理与多端同步**
  - 支持直接粘贴 UID、`@用户名`、主页链接或 App 分享文本添加 B 站与 X 画师。
  - 支持自定义备注、分组筛选与 JSON 一键导入导出。
  - 支持 WebDAV 多端同步画师列表、筛选规则、忽略与已存记录（不同步原图，账号 Cookie 默认不同步）。
- **纯净瀑布流与杂图软过滤**
  - 自动跳过转发、纯文字与视频动态，只呈现图片作品。
  - 内置非画作软过滤，可按细长图比例、小图分辨率、全局或单画师关键词隐藏长截图、表情包与抽奖公告图，随时一键开关还原，避免误杀。
  - 手机端支持单行自动隐藏顶栏、2 列 / 3 列切换、折叠多图动态与长按批量多选。
- **流畅大图预览与按需存原图**
  - 集成 PhotoSwipe 大图浏览，支持双指缩放、下拉关闭、单击全屏沉浸模式、底部单手操作栏以及滑至末尾自动续拉下一页。
  - 刷图预览加载轻量压缩图省流量，选中喜欢的再下载真正无损原图；已存作品自动角标标记去重，并可在「已存」画廊统一查看与复制路径。
- **纯本地运行与灵活存储**
  - 零远端服务器、零遥测收集，账号凭据与订阅仅保存在你自己的设备本地。
  - **Android**：默认直接保存至系统相册 `Pictures/ArtGlean/<画师名>/`，也支持调用系统文件夹选择器自由指定任意目录。
  - **Windows**：默认绿色便携存放在程序同级 `data/` 目录，不污染系统 `AppData`，并支持系统弹窗自由切换保存目录。

---

## 界面预览

| 桌面端（Windows） | 移动端（Android） |
| :---: | :---: |
| <img src="docs/screenshots/desktop-feed.jpg" width="580" alt="桌面端瀑布流预览" /> | <img src="docs/screenshots/mobile-feed.jpg" width="192" alt="移动端刷图预览" /> |

---

## 快速上手

### 1. 下载安装

前往 [Releases](https://github.com/akihofuyuka/ArtGlean/releases) 页面下载对应安装包：

- **Android**：下载 `ArtGlean-*-android-arm64.apk` 直接安装。
- **Windows**：下载 `ArtGlean-*-windows-x64-portable.zip`（解压即用的绿色便携版）或 `ArtGlean-*-windows-x64-setup.exe`（安装包）。

### 2. 登录账号

打开「设置 -> 账号」完成登录：

- **B 站**：手机端支持一键唤起 B 站 App 授权登录，电脑端支持扫码登录；同时保留网页登录与粘贴 Cookie 兜底。
- **X (Twitter)**：使用内置登录（登录完成后自动提取保存），或手动粘贴 Cookie；如需代理可在「设置 -> 网络代理」中保持跟随系统或填写本地代理地址。

> [!WARNING]
> **X (Twitter) 登录建议使用小号。** X 对第三方工具和高频翻页风控较严，请勿使用主力账号登录，并避免短时间内频繁刷新。

### 3. 添加画师并刷图

进入「画师」页点击「添加」，直接粘贴画师 UID、`@用户名` 或主页链接即可开始浏览；长按图片进入多选批量存原图，或点开大图在底部操作栏单张保存。

---

## 隐私与安全

- 除直接访问 B 站、X 及你主动配置的 WebDAV / 订阅地址外，ArtGlean 不会向任何第三方发送请求或收集使用数据。
- WebDAV 同步默认仅同步画师、规则、忽略与已存去重记录，不上传原图且**默认不同步账号 Cookie**（仅在信任私有网盘并经风险提示确认后方可手动开启）。

---

## 开发与构建

### 环境要求

- Node.js 20+、Rust 1.78+
- **Windows**：Edge WebView2 Runtime、Visual Studio C++ Build Tools
- **Android**：JDK 21、Android SDK（API 36）、Android NDK 27+，并安装目标 `rustup target add aarch64-linux-android`

### 常用命令

```bash
# 安装依赖、前端构建与 Rust 单元测试
npm install
npm run build
cargo test --manifest-path src-tauri/Cargo.toml --lib

# Windows 开发与打包
npm run tauri dev
npm run tauri build

# Android arm64 APK 打包（需配置 JAVA_HOME / ANDROID_HOME / NDK_HOME）
npm run tauri -- android build --apk --target aarch64
```

### GitHub Actions

- **CI**（`.github/workflows/ci.yml`）：推送或 PR 到 `main` 时自动运行前端构建、Rust 单测与桌面端编译检查。
- **Release**（`.github/workflows/release.yml`）：推送 `v*` 标签或手动触发时自动构建 Windows 便携版 / 安装包、Android `arm64-v8a` APK 与 `SHA256SUMS.txt` 并发布 Release。

---

## 致谢

- **应用框架与界面**：[Tauri 2](https://github.com/tauri-apps/tauri)、[Vue 3](https://github.com/vuejs/core)、[Pinia](https://github.com/vuejs/pinia)、[Tailwind CSS](https://github.com/tailwindlabs/tailwindcss)、[Reka UI](https://github.com/unovue/reka-ui)、[Lucide](https://github.com/lucide-icons/lucide)、[PhotoSwipe](https://github.com/dimsemenov/PhotoSwipe)、[@egjs/vue3-infinitegrid](https://github.com/naver/egjs-infinitegrid)、[vue-sonner](https://github.com/xiaoluoboding/vue-sonner)、[node-qrcode](https://github.com/soldair/node-qrcode)
- **Rust 生态**：[reqwest](https://github.com/seanmonstar/reqwest)、[tokio](https://github.com/tokio-rs/tokio)、[rusqlite](https://github.com/rusqlite/rusqlite)、[serde](https://github.com/serde-rs/serde)、[rfd](https://github.com/PolyMeilex/rfd)
- **协议参考**：[SocialSisterYi/bilibili-API-collect](https://github.com/SocialSisterYi/bilibili-API-collect)、[mikf/gallery-dl](https://github.com/mikf/gallery-dl)、[prinsss/twitter-web-exporter](https://github.com/prinsss/twitter-web-exporter)

---

## 免责声明与许可协议

本项目仅供个人学习与合理收藏喜爱画师的公开作品使用。请尊重画师版权，勿将下载的原图用于未经授权的商业用途或二次分发；使用过程中请遵守对应平台的服务条款。

本项目采用 [MIT + No Capture License (MITNC-1.1)](./LICENSE)（`LicenseRef-MITNC-1.1`，Source-Available 许可协议）。
