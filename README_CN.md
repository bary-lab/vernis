# Vernis 4.4

[![CI](https://github.com/bary-lab/vernis/actions/workflows/ci.yml/badge.svg)](https://github.com/bary-lab/vernis/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/bary-lab/vernis)](https://github.com/bary-lab/vernis/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

**纯 Rust 打造的 AI 原生无头图层、3D PBR、APNG/GIF89a 动效、原生矢量图表、HTML/CSS 导入、CMYK 印前审计与实时工作室引擎**

[English](README.md) · [简体中文](README_CN.md) · [DSL 语法参考](DSL_REFERENCE.md) · [基准性能报告](BENCHMARK_REPORT.md) · [竞品深度调研](COMPETITOR_ANALYSIS.md) · [版本迭代日志](ITERATION_LOG.md)

---

**Vernis** 用一个仅 **1.30 MiB** 的零系统依赖纯 Rust 单二进制（或含 `wgpu` Metal/Vulkan/DX12 GPU 加速的 **2.26 MiB** 正式版），同时取代 ImageMagick、400 MB–1.5 GB Headless Chromium / Satori 与繁琐的多尺寸手工切图工作流，并提供 **macOS arm64 / Linux x86_64 / Windows x86_64** 一键 SHA-256 校验安装脚本与全自动 CI 门禁。

专为 **AI 设计智能体与商业视觉工作室**打造，Vernis 4.4 原生融合 Flexbox/Grid 自动布局、**纯 Rust 无缝循环 APNG / GIF89a 动效预告卡（`vernis animate --fx orbit|shimmer|pulse|aurora`）**与分镜总览图、**WCAG 2.1 AA 感知和谐自动配色（`@palette #HEX mode=dark|light`）**、**原生富文本 `markdown` 卡片图层**、**零依赖 HTML + CSS Flexbox/Grid 导入器（`vernis import-html`）**、**6 套内置 100/100 商业启动模板（`vernis init`）**、**印刷印前 CMYK 墨量与安全区审计器（`vernis eval --print`）**、**原生矢量数据可视化图表（`chart bar|donut|sparkline|ring`）**、**W3C Design Tokens / Figma Variables JSON 导入**、**零依赖热重载浏览器设计工作室 IDE（`vernis studio`）**、**单页/多页印刷级 PDF 1.7 导出**、**HiDPI Retina 高分渲染**、**多尺寸全平台响应套件导出（`vernis kit`）**、**多核 3D PBR 光线步进雕塑**、**Apple 液态玻璃折射（`refract`）**、**精简 5 工具 MCP 服务**与 **`eval --autofix`**。

---

## 同机硬核实测对比（vs ImageMagick 7 & Headless Chrome）

测试环境：**Apple MacBook Pro M5（10 核 CPU / 24 GB 内存 / macOS）**，对比 **ImageMagick 7.1.2-38** 与 **Headless Google Chrome**（完整报告见 [`BENCHMARK_REPORT.md`](BENCHMARK_REPORT.md)，可复现脚本 [`benchmarks/run_benchmarks.py`](benchmarks/run_benchmarks.py)）：

![Vernis 同机基准性能对比图](examples/outputs/benchmark_comparison.png)

| 核心维度 | **Vernis Lite**（`release-lite`） | **Vernis Full GPU**（`release-full`） | **ImageMagick 7** | **Headless Chrome** | **Vernis 领先优势** |
| :--- | ---: | ---: | ---: | ---: | :--- |
| **单二进制 / 运行时体积** | **1.08 MB** | **2.04 MB** | 30.0 MB（+动态库） | 1,504.4 MB（Playwright 约 400 MB） | **小 28× – 1,393×** |
| **冷启动延迟** | **1.98 ms** | **15.62 ms** | 5.31 ms | 604.06 ms | **比 Chrome 快 305×** |
| **单张 1200×630 海报** | **467.2 ms** *(含 3D PBR + 丝绸 + 折射)* | **464.8 ms** *(PNG)* | 3,358.9 ms *(仅纯 2D)* | 712.3 ms *(仅纯 2D HTML)* | **比 IM 快 7.2× · 比 Chrome 快 1.5×** *(且自带真 3D 与光学折射)* |
| **单张峰值内存 (Peak RSS)** | **23.7 MB** | **28.3 MB** | 91.8 MB | 207.4 MB | **比 IM 低 3.9× · 比 Chrome 低 8.8×** |
| **50 张批量出图 (1200×630)** | **1.64 s** (JPG, `30.4 张/秒`) / **1.86 s** (PNG, `26.9 张/秒`) | — | 26.72 s (`1.9 张/秒`) | 22.62 s (`2.21 张/秒`) | **比 IM 快 14–16× · 比 Chrome 快 12–14×** |
| **4K / 8K 重负载 GPU 管线** | 156.6 ms (4K) / 456.4 ms (8K) | **44.1 ms** (4K) / **116.3 ms** (8K) | — | — | **Metal `wgpu` 提速 3.6× (4K) / 3.9× (8K)，LUT 达 6.5×** |

---

## 商业级成品画廊（100% 无头直出 · `eval` 全员 100/100 满分）

以下所有海报均由 Vernis 从纯文本 `.vrn` 源码 **100% 本地无头渲染**（无 Blender、无浏览器、无 Figma、无 Photoshop），全部经过高分辨率肉眼逐像素精修并通过 `vernis eval` **100/100 PASS** 自动化门禁。

### 1. 科技发布 OG 封面图（`1200×630` · 3D PBR 虹彩玻璃环形结、域扭曲丝绸流光、液态玻璃 `refract(16)` 折射、RGB 贝塞尔曲线与 Code-128 构建码）
> 源码：[`examples/posters/01_tech_launch_og.vrn`](examples/posters/01_tech_launch_og.vrn) · 同步导出 PNG / JPEG / WebP / SVG

![科技发布 OG 封面图](examples/outputs/01_tech_launch_og.png)

### 2. 高奢旗舰产品精修广告（`1200×1600` · 3D PBR 拉丝钛金耳机、黑曜石镜面地板倒影、体积丁达尔光束、声学频响工程图、Code-128 序列号与可扫二维码）
> 源码：[`examples/posters/02_ecommerce_product.vrn`](examples/posters/02_ecommerce_product.vrn)

![电商精修产品海报](examples/outputs/02_ecommerce_product.png)

### 3. 典藏黑胶 / 播客专辑封面（`1400×1400` · 3D PBR 液态水银声学球体、10 圈微纹黑胶唱片、环形弯曲唱片中标、示波器波形、Code-128 与二维码）
> 源码：[`examples/posters/03_podcast_album_cover.vrn`](examples/posters/03_podcast_album_cover.vrn)

![播客专辑艺术封面](examples/outputs/03_podcast_album_cover.png)

### 4. App Store 拉丝钛金属旗舰样机长图（`1242×2400` · 屏内嵌真实 3D 晶体环实时编辑器、RGB 曲线、直方图、3D LUT 胶片条与 3D 液态玻璃悬浮标注）
> 源码：[`examples/posters/04_appstore_mockup.vrn`](examples/posters/04_appstore_mockup.vrn)

![App Store 手机样机展示长图](examples/outputs/04_appstore_mockup.png)

### 5. 瑞士美术馆建筑双年展海报（`1200×1600` · 3D PBR 粗野主义混凝土与棱镜展亭、棉质艺术纸、正片叠底丝印网点、3D 液态玻璃展证、条码与电子票二维码）
> 源码：[`examples/posters/08_swiss_exhibition_3d.vrn`](examples/posters/08_swiss_exhibition_3d.vrn)

![瑞士美术馆建筑双年展海报](examples/outputs/08_swiss_exhibition_3d.png)

### 6. 50 张数据驱动批量营销图压测（10 核并行 **1.64 秒** JPG `30.4 张/秒` / **1.86 秒** PNG · 含液态玻璃折射、体积光、趋势曲线、独立条码与二维码）
> 模板：[`examples/posters/05_batch_marketing_template.vrn`](examples/posters/05_batch_marketing_template.vrn) · 数据集：[`examples/posters/campaigns_50.json`](examples/posters/campaigns_50.json)

![50 张批量营销图拼版预览](examples/outputs/05_batch_50_contact_sheet.png)

### 7. AI 视觉审计与自动修复实证（`vernis eval --autofix`：`20/100 FAIL` → `100/100 PASS`）
> 左侧：植入人脸遮挡、WCAG 对比度不足、文本截断、元素越界的缺陷海报；右侧：经 2 轮自动闭环修复，注入毛玻璃底衬与暗角、规避主体中心并完成重排。源码：[`examples/posters/06_autofix_demo.vrn`](examples/posters/06_autofix_demo.vrn)

![Autofix 修复前后对比](examples/outputs/06_autofix_before_after.png)

### 8. 4K UHD 发布会主视觉海报（`3840×2160` · 1440px 3D PBR 玻璃环形结 + 120px 液态玻璃折射 + 4K 四面体 3D LUT）
> 源码：[`examples/posters/07_4k_keynote_poster.vrn`](examples/posters/07_4k_keynote_poster.vrn)

![4K UHD 发布会海报](examples/outputs/07_4k_keynote_poster.jpg)

### 9. 一稿多尺寸全平台响应式营销套件（`vernis kit` · 1 套 `.vrn` 源码自动适配 5 大平台比例且全员 `100/100 PASS`：OG / Twitter / YouTube / 小红书 / IG Story）
> 模板：[`examples/posters/09_responsive_social_kit.vrn`](examples/posters/09_responsive_social_kit.vrn)

![全平台响应式营销套件拼版预览](examples/outputs/09_responsive_social_kit_sheet.png)

### 10. 金融科技与 AI 算力年度数据长图（`1200×1600` · W3C Design Tokens 驱动 + 原生 `sparkline`/`bar`/`donut`/`ring` 矢量图表 + 液态玻璃 & 3D PBR）
> 源码：[`examples/posters/10_fintech_infographic_charts.vrn`](examples/posters/10_fintech_infographic_charts.vrn) · Design Tokens：[`examples/tokens/fintech_brand.json`](examples/tokens/fintech_brand.json)

![金融科技与 AI 算力年度矢量图表长图](examples/outputs/10_fintech_infographic_charts.png)

### 11. Satori / Playwright HTML + CSS 一键迁移卡片（`1200×630` · 零依赖 `vernis import-html` 直出 Flexbox/Grid/渐变/磨砂玻璃/内联 SVG，CPU 仅 `73.2 ms`，`100/100 PASS`）
> HTML 源码：[`examples/html/satori_migration_card.html`](examples/html/satori_migration_card.html) → 自动生成 DSL：[`examples/posters/11_html_migrated_og.vrn`](examples/posters/11_html_migrated_og.vrn)

![HTML 与 CSS 导入生成的 OG 卡片](examples/outputs/11_html_migrated_og.png)

### 12. Product Hunt / README 动效发布预告卡（`1200×630` · `@palette #6366F1 mode=dark` 自动配色 + 原生 `markdown` 特性卡片 + 360° 3D PBR 轨道旋转 APNG `1.42 MiB` 与分镜总览，`100/100 PASS`）
> 源码：[`examples/posters/12_animated_producthunt_card.vrn`](examples/posters/12_animated_producthunt_card.vrn) · 循环动图：[`12_animated_producthunt_card.apng`](examples/outputs/12_animated_producthunt_card.apng) · 分镜表：[`12_animated_producthunt_sheet.png`](examples/outputs/12_animated_producthunt_sheet.png)

![Product Hunt 动效发布预告卡](examples/outputs/12_animated_producthunt_card.png)

![动画分镜预览表](examples/outputs/12_animated_producthunt_sheet.png)

---

## 核心技术规格

- **两档精简单二进制（Fat LTO + Strip）**
  - **Lite 档（`1.30 MiB`，低于 `<= 1.38 MiB` 红线）**：纯 CPU + 全面 `aarch64` NEON SIMD，零系统动态库依赖，内建 APNG/GIF89a 动效引擎、`@palette` 自动配色、`markdown` 图层、HTML/CSS 导入器、6 套商业模板、CMYK 印前审计、热重载 Studio IDE、原生矢量图表引擎与单/多页印刷级 PDF 1.7。
  - **正式 GPU 档（`2.26 MiB`，低于 `<= 2.35 MiB` 红线）**：通过 `--features gpu` 开启无头 `wgpu`（Metal / Vulkan / DX12）多尺度高斯金字塔模糊与持久缓冲池，4K 重负载仅 **44.1 ms**、8K 仅 **116.3 ms**。
- **3D PBR 光线步进雕塑 + 生成式着色器 + 液态玻璃折射**
  - **`sculpture`**：6 款工作室级 3D SDF 雕塑（`torus-knot`、`headphones`、`chrome-orb`、`prism-arch`、`crystal-rings`、`liquid-ribbon`），5 套线性空间 PBR 材质（`glass`、`titanium`、`chrome`、`obsidian-gold`、`ceramic`），GGX 高光、Schlick Fresnel 虹彩、ACES 电影色调映射、2×2 边缘超采样，并原生支持 `scale: 1 -1;` 无损镜面地板倒影。
  - **5 大生成式程序化着色器**：`silk-waves`、`topography`、`caustics`、`ray-burst`、`bokeh`，叠加 `brushed-metal`、`halftone`、`paper-grain`、`scanlines`。
  - **Apple 液态玻璃折射**：`backdrop-blur: 24 saturate(1.6) refract(14);` 基于双通 Chamfer 欧氏距离场实现曲面边缘光学放大、RGB 棱镜色散与方向性 Fresnel 高光。
- **排版、矢量、条码与 AI 原生闭环**
  - Flexbox + CSS Grid + 9 点锚点、3×3 投影 3D 透视、`mmap` 零拷贝字体集合、中英混排避头尾、矢量环形弯曲排字、富文本行内样式、ISO 二维码（`qr`）、**ISO Code-128B 条形码（`barcode`）**、多图形 SVG 导入（`svg`）。
  - `.vrn` 管道式声明 DSL + **精简 5 工具 MCP 服务（`vernis mcp`）** + 像素级 **`vernis eval --autofix`**。

---

## 一键校验安装（自动验证 SHA-256）

自动识别平台、核验 `SHA256SUMS.txt` 并安装至 `~/.local/bin`（可通过 `VERNIS_INSTALL_DIR` 自定义目录）：

```bash
# macOS (Apple Silicon arm64) & Linux (x86_64) — GPU 加速版（~2.26 MiB，默认）
curl -fsSL https://raw.githubusercontent.com/bary-lab/vernis/main/install.sh | sh

# macOS & Linux — Lite 纯 CPU 版（~1.30 MiB，零 GPU 依赖）
curl -fsSL https://raw.githubusercontent.com/bary-lab/vernis/main/install.sh | sh -s -- --lite
```

```powershell
# Windows (x86_64 PowerShell) — GPU 加速版（默认）
irm https://raw.githubusercontent.com/bary-lab/vernis/main/install.ps1 | iex

# Windows (x86_64 PowerShell) — Lite 纯 CPU 版
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/bary-lab/vernis/main/install.ps1))) -Lite
```

也可在 [GitHub Releases](https://github.com/bary-lab/vernis/releases) 手动下载 `.tar.gz` / `.zip` 预编译压缩包。

## 从源码构建与快速上手

```bash
# 构建 Lite 档纯 CPU 单二进制（1.30 MiB）
cargo build --profile release-lite --no-default-features

# 构建正式 GPU 加速档单二进制（2.26 MiB，含 wgpu）
cargo build --profile release-full --features gpu

# 将任意 .vrn 海报渲染为无缝循环 APNG / GIF89a 动效卡 + 分镜总览图
./target/release-lite/vernis animate examples/posters/12_animated_producthunt_card.vrn \
  -o teaser.apng --frames 12 --fps 12 --fx orbit --sheet storyboard.png

# 一秒初始化 6 套内置 100/100 商业模板
./target/release-lite/vernis init --list
./target/release-lite/vernis init --template poster -o swiss_poster.vrn

# 一键将 Satori / Playwright / Tailwind HTML+CSS 转换为原生 .vrn
./target/release-lite/vernis import-html examples/html/satori_migration_card.html -o card.vrn --size 1200x630
./target/release-lite/vernis render card.vrn -o card.png

# 印前 CMYK 墨量（TAC <= 300%）、3 mm 裁切安全区与 >= 6pt 字体可读性审计
./target/release-lite/vernis eval swiss_poster.vrn --print --dpi 300 --bleed-mm 3

# 单张出图（支持 W3C Design Tokens、原生矢量图表、PNG / JPG / WebP / SVG / 印刷级 PDF 1.7 + Retina @2x）
./target/release-lite/vernis render examples/posters/10_fintech_infographic_charts.vrn -o report.png
./target/release-lite/vernis render examples/posters/01_tech_launch_og.vrn -o og_2x.png --scale 2
./target/release-lite/vernis render examples/posters/08_swiss_exhibition_3d.vrn -o print.pdf --bleed 36 --crop-marks

# 启动零依赖实时热重载浏览器工作室 IDE
./target/release-lite/vernis studio examples/posters/10_fintech_infographic_charts.vrn --port 4174

# 一稿生成 5 大平台响应式营销套件 + 拼版预览图 + 多页印刷级 PDF 画册
./target/release-lite/vernis kit examples/posters/09_responsive_social_kit.vrn \
  --presets og,twitter,youtube,xhs,ig-story -o out/kit \
  --contact-sheet out/kit_sheet.png --pdf out/campaign_book.pdf --crop-marks --autofix

# 50 张多核并发批量出图（1.64s JPG / 1.86s PNG）+ 自动拼版预览
./target/release-lite/vernis batch examples/posters/05_batch_marketing_template.vrn \
  --data examples/posters/campaigns_50.json \
  --out-dir out/batch --format jpg --quality 90 --pattern "{{id}}" \
  --contact-sheet out/sheet.png --cols 5

# 视觉审计 + 自动修复并导出对比图
./target/release-lite/vernis eval examples/posters/06_autofix_demo.vrn \
  --autofix --render out/fixed.png --before-after out/before_after.png

# 零警告全量测试与 Clippy 门禁
RUSTFLAGS="-D warnings" cargo test --release
RUSTFLAGS="-D warnings" cargo test --release --features gpu
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --features gpu -- -D warnings
```

完整 `.vrn` 语法详见 [`DSL_REFERENCE.md`](DSL_REFERENCE.md)。MIT License。
