# Vernis 3

**纯 Rust 打造的 AI 原生无头图层与海报设计合成引擎**

[English](README.md) · [简体中文](README_CN.md) · [DSL 语法参考](DSL_REFERENCE.md) · [基准性能报告](BENCHMARK_REPORT.md) · [竞品深度调研](COMPETITOR_ANALYSIS.md) · [版本迭代日志](ITERATION_LOG.md)

---

**Vernis** 用一个仅 **1.05 MB** 的零系统依赖纯 Rust 单二进制（或含 `wgpu` Metal/Vulkan/DX12 GPU 加速的 **2.01 MB** 正式版），同时取代「笨重弱排版的 ImageMagick」与「400 MB–1.5 GB 的 Headless Chromium 截图做海报工作流」。

它专为 **AI 设计智能体与高吞吐商业出图管线**而生：原生融合 Flexbox/Grid 自动布局、**真 3D 透视投影与光学玻璃高光**、中英混排 OpenType 可变字体（支持**矢量环形弯曲文字**与**富文本行内样式**）、24 种 Photoshop & Porter-Duff 混合模式、真背景毛玻璃（Backdrop Blur）、电影级光学特效（**光晕/辉光 Bloom、径向色差、锐化、三向色轮、`.cube` 3D LUT**）、程序化材质（**拉丝金属、网点半调、棉质艺术纸**）、**原生 ISO 二维码**、**多图形 SVG 图标导入**、**精简 5 工具 MCP 服务**，以及像素级视觉审计与自愈引擎 **`eval --autofix`**。

---

## 同机硬核实测对比（vs ImageMagick 7 & Headless Chrome）

测试环境：**Apple MacBook Pro M5（10 核 CPU / 24 GB 内存 / macOS）**，对比 **ImageMagick 7.1.2-38** 与 **Headless Google Chrome** 渲染 1200×630 商业海报（完整报告见 [`BENCHMARK_REPORT.md`](BENCHMARK_REPORT.md)，可复现脚本 [`benchmarks/run_benchmarks.py`](benchmarks/run_benchmarks.py)）：

![Vernis 同机基准性能对比图](examples/outputs/benchmark_comparison.png)

| 核心维度 | **Vernis Lite**（`release-lite`） | **Vernis Full GPU**（`release-full`） | **ImageMagick 7** | **Headless Chrome** | **Vernis 领先优势** |
| :--- | ---: | ---: | ---: | ---: | :--- |
| **单二进制 / 运行时体积** | **1.05 MB** | **2.01 MB** | 30.0 MB（+动态库） | 1,504.4 MB（Playwright 约 400 MB） | **小 29× – 1,430×** |
| **冷启动延迟** | **1.98 ms** | 29.49 ms | 6.17 ms | 538.95 ms | **比 Chrome 快 272×** |
| **单张 1200×630 商业海报** | **96.4 ms** (JPG) / **113.3 ms** (PNG) | **123.9 ms** (PNG) | 3,156.8 ms | 1,071.4 ms (min 720 ms) | **比 IM 快 28–33× · 比 Chrome 快 9.5–11.1×** |
| **单张峰值内存 (Peak RSS)** | **28.4 MB** | **33.0 MB** | 91.8 MB | 208.1 MB | **比 IM 低 3.2× · 比 Chrome 低 7.3×** |
| **50 张批量出图 (1200×630)** | **0.96 s** (JPG, `52.0 张/秒`) / **1.17 s** (PNG, `42.6 张/秒`) | — | 23.62 s (`2.1 张/秒`) | 14.93 s (`3.35 张/秒`) | **比 IM 快 20–25× · 比 Chrome 快 12.7–15.5×** |
| **4K / 8K 重负载 GPU 管线** | 204.4 ms (4K) / 442.0 ms (8K) | **38.0 ms** (4K) / **98.9 ms** (8K) | — | — | **Metal `wgpu` 提速 5.4× (4K) / 4.5× (8K)，LUT 达 8.9×** |

---

## 商业级成品画廊（全无头直出 · `eval` 全员 100/100 满分）

以下所有海报均由 Vernis 从纯文本 `.vrn` 源码 **100% 本地无头渲染**（无浏览器、无 Figma、无 Photoshop），全部经过肉眼逐像素评审精修并通过 `vernis eval` **100/100 PASS** 自动化回归门禁。

### 1. 科技发布 OG 封面图（`1200×630` · 3D 透视液态毛玻璃、光学辉光、SVG 矢量图标与富文本高亮）
> 源码：[`examples/posters/01_tech_launch_og.vrn`](examples/posters/01_tech_launch_og.vrn) · 同步支持 PNG / JPEG / WebP / SVG 四格式导出

![科技发布 OG 封面图](examples/outputs/01_tech_launch_og.png)

### 2. 高奢电商精修产品海报（`1200×1600` · 拉丝钛金属质感、环形弯曲印章、富文本价格锁字与可扫二维码）
> 源码：[`examples/posters/02_ecommerce_product.vrn`](examples/posters/02_ecommerce_product.vrn)

![电商精修产品海报](examples/outputs/02_ecommerce_product.png)

### 3. 播客 / 黑胶专辑艺术封面（`1400×1400` · 环形弯曲黑胶唱片中标、CineStill 辉光、3D LUT 与半调网点）
> 源码：[`examples/posters/03_podcast_album_cover.vrn`](examples/posters/03_podcast_album_cover.vrn)

![播客专辑艺术封面](examples/outputs/03_podcast_album_cover.png)

### 4. App Store 拉丝钛金属手机样机长图（`1242×2400` · SVG 矢量 UI 图标、OLED 玻璃反光与悬浮毛玻璃胶囊）
> 源码：[`examples/posters/04_appstore_mockup.vrn`](examples/posters/04_appstore_mockup.vrn)

![App Store 手机样机展示长图](examples/outputs/04_appstore_mockup.png)

### 5. 瑞士美术馆建筑双年展海报（`1200×1600` · 浅色棉质艺术纸、正片叠底半调叠印、3D 透视毛玻璃展证、弯曲印章与电子票二维码）
> 源码：[`examples/posters/08_swiss_exhibition_3d.vrn`](examples/posters/08_swiss_exhibition_3d.vrn)

![瑞士美术馆建筑双年展海报](examples/outputs/08_swiss_exhibition_3d.png)

### 6. 50 张数据驱动多语种批量营销图压测（10 核并行 **0.96 秒** JPG `52 张/秒` / **1.17 秒** PNG + 自动拼版总览）
> 模板：[`examples/posters/05_batch_marketing_template.vrn`](examples/posters/05_batch_marketing_template.vrn) · 数据集：[`examples/posters/campaigns_50.json`](examples/posters/campaigns_50.json)

![50 张批量营销图拼版预览](examples/outputs/05_batch_50_contact_sheet.png)

### 7. AI 视觉审计与自动修复实证（`vernis eval --autofix`：`20/100 FAIL` → `100/100 PASS`）
> 左侧：故意植入「人脸/主体遮挡、WCAG 对比度不足、文本截断溢出、元素越界」的缺陷海报；右侧：引擎经 2 轮自动闭环修复，自动注入毛玻璃底衬与柔和暗角、规避主体中心并优化排版。源码：[`examples/posters/06_autofix_demo.vrn`](examples/posters/06_autofix_demo.vrn)

![Autofix 修复前后对比](examples/outputs/06_autofix_before_after.png)

### 8. 4K UHD 发布会主视觉海报（`3840×2160` · 120–150px Metal GPU 金字塔模糊 + 四面体 3D LUT）
> 源码：[`examples/posters/07_4k_keynote_poster.vrn`](examples/posters/07_4k_keynote_poster.vrn)

![4K UHD 发布会海报](examples/outputs/07_4k_keynote_poster.jpg)

---

## 核心技术规格

- **两档精简单二进制（Fat LTO + Strip）**
  - **Lite 档（`1.05 MB`，低于 `<= 1.8 MB` 红线 42%）**：纯 CPU + 全面 `aarch64` NEON SIMD（含半透明 SourceOver、滤色 Screen、线性减淡、实色蒙版与毛玻璃插值），零系统动态库依赖。
  - **正式 GPU 档（`2.01 MB`，低于 `<= 4.5 MB` 红线 55%）**：通过 `--features gpu` 开启无头 `wgpu`（Metal / Vulkan / DX12）多尺度高斯金字塔模糊与持久缓冲池，4K 重负载仅 **38.0 ms**、8K 重负载仅 **98.9 ms**（`< 2.5 MP` 智能直走零延迟 CPU SIMD）。
- **现代 UI 级排版、3D 透视与矢量内核**
  - 完整 **Flexbox + CSS Grid + 9 点锚点** 自动布局引擎；支持 **3×3 投影单应性 3D 透视（`rotate-x`/`rotate-y`/`perspective`/`sheen`）**，连带背景毛玻璃精准投影变形。
  - 零拷贝 `mmap` 系统字体集合加载，支持 OpenType 可变字重、中英混排避头尾换行、**矢量环形弯曲排字（`arc-radius`/`arc-angle`/`arc-inside`）**与**富文本行内样式（`rich: true`）**。
  - 内置纯 Rust **ISO/IEC 18004 二维码原语（`qr`）**与**多图形 SVG 矢量图标导入器（`svg`）**。
- **设计师级图层合成、光学特效与程序化材质**
  - **24 种 Porter-Duff & Photoshop 混合模式**、紧凑 ROI 裁切蒙版、Alpha/亮度蒙版、2-转置 O(1) Kovesi 高斯模糊、真背景毛玻璃与多层柔和投影。
  - **电影级光学与调色**：`.cube` 3D LUT 四面体插值 + 6 套预设、**光学辉光/光晕（`bloom`）**、**径向色差（`chromatic`）**、**非锐化掩模锐化（`sharpen`）**、**三向阴影/高光色轮**、暗角与胶片颗粒。
  - **程序化表面材质**：`brushed-metal`（各向异性拉丝金属）、`halftone`（旋转丝印网点）、`paper-grain`（棉质艺术纸）、`scanlines`（扫描线）。
- **AI 原生闭环**
  - `.vrn` 管道式声明 DSL + **精简 5 工具 MCP 服务（`vernis mcp`）** + 像素级 **`vernis eval --autofix`**（支持 3D 投影四边形精确 WCAG 采样、环形文字环带采样、二维码可扫性审计、文字截断/越界/重叠与 YCbCr 人脸主体避让）。

---

## 构建与快速上手

```bash
# 构建 Lite 档纯 CPU 单二进制（1.05 MB）
cargo build --profile release-lite

# 构建正式 GPU 加速档单二进制（2.01 MB，含 wgpu）
cargo build --profile release-full --features gpu

# 单张出图（支持 PNG / JPG / WebP / SVG）
./target/release-lite/vernis render examples/posters/08_swiss_exhibition_3d.vrn -o exhibition.png

# 50 张亚秒级并发批量出图（0.96s JPG / 1.17s PNG）+ 自动生成拼版预览
./target/release-lite/vernis batch examples/posters/05_batch_marketing_template.vrn \
  --data examples/posters/campaigns_50.json \
  --out-dir out/batch --format jpg --quality 90 \
  --contact-sheet out/sheet.png --cols 5

# 视觉审计 + 自动修复并导出对比图
./target/release-lite/vernis eval examples/posters/06_autofix_demo.vrn \
  --autofix --render out/fixed.png --before-after out/before_after.png

# 运行 4K / 8K GPU vs CPU 算子微基准测试
./target/release-full/vernis bench
./target/release-full/vernis bench --8k
```

---

## MCP 接入配置 & 零警告测试

```json
{
  "mcpServers": {
    "vernis": {
      "command": "/path/to/vernis/target/release-lite/vernis",
      "args": ["mcp"]
    }
  }
}
```

```bash
RUSTFLAGS="-D warnings" cargo test --release
RUSTFLAGS="-D warnings" cargo test --release --features gpu
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --features gpu -- -D warnings
```

完整 `.vrn` 语法详见 [`DSL_REFERENCE.md`](DSL_REFERENCE.md)。MIT License。
