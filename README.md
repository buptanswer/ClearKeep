# ClearKeep — Windows 11 智能画质去重与重复文件清理工具

> **只保留最清晰的那一份。**
> 轻量、纯本地、高颜值（Tauri v2 + Rust + React）的 Windows 11 桌面工具：自动识别文件夹中被微信压缩、缩放、转格式或重命名的重复照片与视频并保留最清晰版本；同时查出重复的 `docx` / `pptx` / `xlsx` / `pdf` 等文件，默认不自动勾选删除，交由你安心决定。

---

## 为什么做这个工具？

日常整理手机相册、电脑备份和微信接收文件时，最头疼的不是“完全一样的文件”，而是这些占满硬盘的隐形重复：

- **微信 / QQ 压缩副本**：发给别人或没勾选原图，同一张照片变成 `mmexportxxxx.jpg`，分辨率变小、画质变糊、EXIF 丢失；
- **格式与容器转换**：同一张图存成了 `.jpg` / `.png` / `.webp` / `.heic`，同一段视频存成了 `.mov` 与低码率 `.mp4`，传统 MD5 工具完全识别不出；
- **完全相同但改了名**：`IMG_001.jpg` 和 `IMG_001 (1).jpg` 或分散在多个子目录里的备份；
- **重复的文档与资料**：不同课程/项目目录里的 `docx`、`pptx`、`pdf`、`zip`，有些是误存，有些是你刻意多处备份——不应该被工具擅自删掉。

**ClearKeep** 专为这 4 类痛点设计，一切扫描与计算 **100% 在本机完成，绝不上传任何文件**。

---

## 核心功能

### 1. 照片智能画质去重
- 采用 **64 位 DCT pHash + dHash + 16 块局部 SSIM + 色彩 MAD** 四重校验，精准识别微信压缩、缩放、格式转换与 EXIF 旋转差异，同时有效避免误判相似风景。
- **自动挑选最清晰版本**：综合分辨率、原生拉普拉斯锐度（防止误保模糊放大图）、归一化 Sobel 细节能量、编码效率修正 bpp、相机 EXIF 与原文件名规范度。
- **内置画质检视器**：支持 **可拖动卷帘对比** 与 **并排同步放大（1× / 2× / 4× 拖拽平移）**，肉眼一秒确认细节差异。

### 2. 视频智能去重（需本机 FFmpeg）
- 调用本地 `ffprobe` / `ffmpeg`（`CREATE_NO_WINDOW` 静默无黑框）在视频多个时间点高速抽取关键帧生成指纹，并拼接 **5 帧胶片预览条**。
- 支持识别跨容器（`.mov` / `.mp4` / `.mkv`）、降分辨率、降码率以及轻度首尾裁剪（±0.2~0.8s）的压缩副本。
- **内置双视频同步播放器**：基于本地 `Range` 流式协议（206 Partial Content），支持同步播放/暂停与进度条联动跳转；遇到特殊编码可一键用系统播放器打开。
- 未安装 FFmpeg 时自动优雅降级为**视频完全一致（BLAKE3 哈希）查重**，并在首页提示一键安装命令（`winget install Gyan.FFmpeg`）。

### 3. 文档及其他文件查重（安全决策模式）
- 覆盖 `docx` / `pptx` / `xlsx` / `pdf` / `txt` / `zip` / `7z` 等所有其他文件。
- **OOXML 内容级比对**（可开关）：对于 `.docx` / `.pptx` / `.xlsx`，自动忽略 `docProps/core.xml`、`docProps/app.xml` 中的保存时间与属性变化，识别正文和插图完全一致但重新保存过的副本。
- **默认「暂不删除」**：绝不自动替你勾选文档清理；高亮展示所在子目录，提供 **保留最新 / 保留最早 / 保留最短路径 / 全部保留（支持记住忽略）/ 只留此份** 以及一键打开/定位文件夹。

### 4. 安全清理与可逆还原
- 清理前弹窗列出明细与按类别统计，默认 **移至 Windows 回收站**。
- 可选 **移至隔离文件夹**，按原目录结构归档，并在「清理历史」中支持 **一键还原**。
- 每次扫描指纹与缩略图缓存于本地 SQLite（`%LOCALAPPDATA%\ClearKeep\`），二次重扫飞快；支持导出 **Markdown** 与 **UTF-8 BOM CSV（Excel 打开不乱码）** 报告。

---

## 技术能力与边界（实话实说）

| 场景 | 自动识别效果 | 说明 |
| --- | --- | --- |
| 完全相同的文件（不同名称/目录） | 100% 精准 | 三阶段 BLAKE3 哈希 |
| 微信/QQ 压缩、缩放、去 EXIF 的照片 | 极高准确率 | pHash + dHash + 16 块 SSIM + 色彩复核 |
| 同场景格式转换（JPG/PNG/WebP/HEIC）与旋转 | 极高准确率 | 解码前统一按 EXIF Orientation 校正 |
| 同图不同码率/分辨率/容器视频（含轻度裁剪） | 极高准确率 | 需本机 FFmpeg；时间偏移 `{-1, 0, +1}` 对齐 |
| 仅保存时间不同的 `docx` / `pptx` / `xlsx` | 100% 精准 | 排除 `docProps` 易变 XML 后哈希 |
| 大幅裁剪、重度滤镜或加水印边框 | 有限 | 为防止误判，建议在宽松模式人工复核 |
| 连拍/同场景不同瞬间 | 默认不合并 | 宽松模式下以「疑似相似 · 待核对」呈现，不自动勾选 |

更多算法细节见 [docs/ALGORITHM.md](docs/ALGORITHM.md)。

---

## 快速开始

### 方式一：直接下载便携版（推荐）
前往 [Releases](../../releases) 下载最新的 `ClearKeep-v1.0.0-win64-portable.zip`（或 `ClearKeep.exe`），解压双击即可使用（依赖 Windows 11 自带的 Edge WebView2 运行时，无需安装 Python 或额外运行库）。

> **提示**：如需启用视频画质去重与 `.heic`/`.avif` 解码，推荐先安装 FFmpeg：
> ```powershell
> winget install Gyan.FFmpeg
> ```

### 方式二：从源码构建

前置依赖：Node.js 20+、Rust (MSVC toolchain)、Visual Studio Build Tools (C++ 桌面开发)。

```powershell
git clone https://github.com/buptanswer/ClearKeep.git
cd ClearKeep
npm install

# 开发模式
npm run tauri dev

# 运行后端单元测试与集成测试（含真实 FFmpeg 视频测试）
cargo test --manifest-path src-tauri/Cargo.toml

# 打包便携版发布产物
powershell -ExecutionPolicy Bypass -File scripts/build-release.ps1
```

---

## 目录结构

```text
ClearKeep/
├─ src/                        # React 19 + TypeScript + Tailwind v4 前端
│  ├─ components/              # 拖放首页、进度、媒体卡片、对比器、文档列表、历史与设置
│  ├─ lib.ts                   # Tauri IPC 封装与格式化工具
│  └─ types.ts                 # 前后端数据结构定义
├─ src-tauri/                  # Tauri v2 + Rust 核心引擎
│  ├─ src/scanner/             # walker / exact / office / photo / video / matcher / ranker
│  ├─ src/cache.rs             # SQLite 指纹缓存、忽略列表、清理历史
│  ├─ src/cleaner.rs           # 回收站 / 隔离区 / 一键还原 / 报告导出
│  ├─ src/protocol.rs          # clearkeep:// 自定义协议（含视频 Range 流式播放）
│  └─ tests/                   # 照片/视频/OOXML/还原全链路集成测试
├─ scripts/                    # 图标生成与发布打包脚本
├─ docs/ALGORITHM.md           # 感知哈希与画质排序算法详解
└─ .github/workflows/          # CI 测试与 Tag 自动发布工作流
```

---

## 隐私与许可

- 无遥测、无联网上传、无广告；所有哈希、指纹与缩略图仅保存在 `%LOCALAPPDATA%\ClearKeep\`，可在「设置」中随时一键清空。
- 基于 [MIT License](LICENSE) 开源。
