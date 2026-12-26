# Vernis

**纯 Rust 打造的 AI 原生无头图层与海报设计合成引擎**

[English](README.md) · [简体中文](README_CN.md) · [DSL 语法参考](DSL_REFERENCE.md) · [基准性能报告](BENCHMARK_REPORT.md) · [竞品深度调研](COMPETITOR_ANALYSIS.md) · [版本迭代日志](ITERATION_LOG.md)

---

**Vernis** 用一个仅 **1.00 MB** 的零系统依赖纯 Rust 单二进制（或含 `wgpu` Metal/Vulkan/DX12 GPU 加速的 **1.96 MB** 正式版），同时取代「笨重且弱排版的 ImageMagick」与「400 MB–1.5 GB 的 Headless Chromium 截图做海报工作流」。

它从第一天起便为 **AI 设计智能体与高吞吐商业出图管线**而生：原生融合 Flexbox/Grid 自动布局、中英混排 OpenType 可变字体、24 种 Photoshop 与 Porter-Duff 图层混合模式、真背景毛玻璃（Backdrop Blur）、多层柔和投影、电影级 `.cube` 3D LUT 调色、声明式管道合成 DSL（`.vrn`）、**精简 5 工具 MCP 服务**，以及可自动修复排版与对比度缺陷的 **`eval --autofix`** 像素级视觉审计引擎。

---

## 同机硬核实测对比（vs ImageMagick 7 & Headless Chrome）

测试环境：**Apple MacBook Pro M5（10 核 CPU / 24 GB 内存 / macOS）**，对比 **ImageMagick 7.1.2-38** 与 **Headless Google Chrome** 渲染同等复杂度的 1200×630 商业海报（完整数据见 [`BENCHMARK_REPORT.md`](BENCHMARK_REPORT.md)，可复现脚本 [`benchmarks/run_benchmarks.py`](benchmarks/run_benchmarks.py)）：

![Vernis 同机基准性能对比图](examples/outputs/benchmark_comparison.png)

| 核心维度 | **Vernis Lite**（`release-lite`） | **Vernis Full GPU**（`release-full`） | **ImageMagick 7** | **Headless Chrome** | **Vernis 领先优势** |
| :--- | ---: | ---: | ---: | ---: | :--- |
| **单二进制 / 运行时体积** | **1.00 MB** | **1.96 MB** | 30.0 MB（+动态库） | 1,504.4 MB（Playwright 约 400 MB） | **小 30× – 1,500×** |
| **冷启动延迟** | **2.23 ms** | 14.85 ms | 4.65 ms | 489.93 ms | **比 Chrome 快 220×** |
| **单张 1200×630 商业海报** | **145.0 ms** (JPG) / **209.9 ms** (PNG) | 227.2 ms (PNG) | 3,814.9 ms | 719.2 ms | **比 IM 快 18–26× · 比 Chrome 快 3.4–5.0×** |
| **单张峰值内存 (Peak RSS)** | **22.7 MB** | **38.6 MB** | 91.8 MB | 207.5 MB | **比 IM 低 4.0× · 比 Chrome 低 9.1×** |
| **50 张批量出图 (1200×630)** | **1.44 s** (JPG, `34.6 张/秒`) / **1.93 s** (PNG, `25.9 张/秒`) | — | 32.41 s (`1.5 张/秒`) | 21.12 s (`2.37 张/秒`) | **比 IM 快 16.8–22.4× · 比 Chrome 快 10.9–14.6×** |
| **4K / 8K 重负载 GPU 管线** | 222.1 ms (4K) / 908.4 ms (8K) | **86.9 ms** (4K) / **289.7 ms** (8K) | — | — | **Metal `wgpu` 提速 2.6× (4K) / 3.1× (8K)，LUT 提速 6.8×** |

---

## 商业级成品画廊（全无头直出 · `eval` 全员 100/100 满分）

以下所有海报均由 Vernis 从纯文本 `.vrn` 源码 **100% 本地无头渲染**（无浏览器、无 Figma、无 Photoshop），全部经过肉眼逐像素精修并通过 `vernis eval` **100/100 PASS** 自动化回归门禁。

### 1. 科技发布 OG 封面图（`1200×630` · 真毛玻璃、极光网格渐变与连续光晕曲线）
> 源码：[`examples/posters/01_tech_launch_og.vrn`](examples/posters/01_tech_launch_og.vrn) · 同步支持 PNG / JPEG / WebP / SVG 四格式导出

![科技发布 OG 封面图](examples/outputs/01_tech_launch_og.png)

### 2. 高奢电商精修产品海报（`1080×1440` · 棚拍轮廓光、拉丝钛金属耳罩与中英杂志级排版）
> 源码：[`examples/posters/02_ecommerce_product.vrn`](examples/posters/02_ecommerce_product.vrn)

![电商精修产品海报](examples/outputs/02_ecommerce_product.png)

### 3. 播客 / 黑胶专辑艺术封面（`1400×1400` · 锥形黑胶唱片反光、电影 3D LUT 与胶片颗粒）
> 源码：[`examples/posters/03_podcast_album_cover.vrn`](examples/posters/03_podcast_album_cover.vrn)

![播客专辑艺术封面](examples/outputs/03_podcast_album_cover.png)

### 4. App Store 钛金属手机样机展示长图（`1080×2200` · 悬浮毛玻璃标注胶囊与 44 处文字零碰撞）
> 源码：[`examples/posters/04_appstore_mockup.vrn`](examples/posters/04_appstore_mockup.vrn)

![App Store 手机样机展示长图](examples/outputs/04_appstore_mockup.png)

### 5. 50 张数据驱动多语种批量营销图压测（10 核并行 `1.44 s` JPG / `1.93 s` PNG + 自动拼版预览图）
> 模板：[`examples/posters/05_batch_marketing_template.vrn`](examples/posters/05_batch_marketing_template.vrn) · 数据集：[`examples/posters/campaigns_50.json`](examples/posters/campaigns_50.json)

![50 张批量营销图拼版预览](examples/outputs/05_batch_50_contact_sheet.png)

### 6. AI 视觉审计与自动修复实证（`vernis eval --autofix`：`20/100 FAIL` → `100/100 PASS`）
> 左侧：故意植入「人脸/主体遮挡、WCAG 对比度不足、文本截断溢出、元素越界」的缺陷海报；右侧：引擎经 2 轮自动闭环修复，自动注入毛玻璃底衬与柔和暗角、规避主体中心并优化排版。源码：[`examples/posters/06_autofix_demo.vrn`](examples/posters/06_autofix_demo.vrn)

![Autofix 修复前后对比](examples/outputs/06_autofix_before_after.png)

### 7. 4K UHD 发布会主视觉海报（`3840×2160` · 120–150px 超大模糊核 + 四面体 3D LUT）
> 源码：[`examples/posters/07_4k_keynote_poster.vrn`](examples/posters/07_4k_keynote_poster.vrn)

![4K UHD 发布会海报](examples/outputs/07_4k_keynote_poster.jpg)

---

## 核心技术规格

- **两档精简单二进制（Fat LTO + Strip）**
  - **Lite 档（`1.00 MB`，远低于 `<= 1.8 MB` 红线）**：纯 CPU + Apple Silicon `aarch64` NEON SIMD 多核并行，零系统动态库依赖。
  - **正式 GPU 档（`1.96 MB`，远低于 `<= 4.5 MB` 红线）**：通过 `--features gpu` 开启无头 `wgpu`（Metal / Vulkan / DX12）WGSL 计算着色器，为 4K/8K 极光网格、超大半径高斯模糊与 3D LUT 调色提供最高 6.8× GPU 加速。
- **现代 UI 级排版与矢量内核**
  - 完整 **Flexbox + CSS Grid + 9 点锚点（Anchor）** 自动布局引擎，内置中英文固有尺寸测量。
  - 解析面积覆盖抗锯齿光栅化、Apple/Figma 连续曲率圆角（Squircle）、完整 SVG `d="..."` 路径（含椭圆弧）、无缝双轮廓连续曲线描边（消除大弧度描边裂缝）。
  - 零拷贝 `mmap` 系统字体集合加载（`.ttf`/`.otf`/`.ttc`），支持 OpenType 可变字重（`wght`）、中英混排逐字符回退、中文避头尾（Kinsoku）换行、字距追踪、渐变填充字、描边字与多层文字投影。
- **设计师级图层合成、光学滤镜与电影调色**
  - **24 种混合模式**：完整 Porter-Duff 合成算子 + Photoshop 可分离与 HSL 混合模式（`Multiply` / `Screen` / `Overlay` / `SoftLight` / `ColorDodge` / `PlusLighter` / `Hue` / `Saturation` / `Color` / `Luminosity` 等），支持裁切蒙版、Alpha 蒙版与亮度蒙版。
  - **O(1) 高斯模糊 & 真背景毛玻璃（Backdrop Blur）**：Kovesi 三遍滑动窗 + 缓存分块多线程转置，支持毛玻璃鲜艳度增强、微噪点与边缘防漏色采样，配合紧凑 ROI 局部隔离加速 4×–30×。
  - **电影级调色与 3D LUT**：支持任意 Adobe/DaVinci `.cube` 文件四面体插值，内置 6 套设计师胶片预设（`kodak-portra` / `cinestill-800t` / `teal-orange` / `fuji-velvia` / `editorial-matte` / `noir-silver`），支持色阶、自然饱和度、色温色调、双色调、光学暗角与中间调胶片颗粒。
  - **全格式导出**：纯 Rust 原生 PNG / JPEG / WebP 与矢量 SVG。
- **AI 原生闭环**
  - **管道式图层合成 DSL（`.vrn`）**：支持 `$变量`、`{{param | default}}` 模板批量注入、`alpha()`/`lighten()`/`darken()` 色彩运算、`@style` 复用样式与 `|> grade` 管道算子。
  - **Slim 5 工具 MCP 服务（`vernis mcp`）**：零依赖 JSON-RPC 2.0 stdio 服务，仅暴露 `vernis_render` / `vernis_eval` / `vernis_batch` / `vernis_inspect` / `vernis_dsl_guide` 5 个高价值工具，极低上下文开销。
  - **像素级视觉审计与自愈（`vernis eval --autofix`）**：通过无文字背景重绘真实采样前景字与底图的 WCAG 2.1 对比度，精准检测文字截断/溢出、越界、文字重叠与 YCbCr 肤色人脸/主体遮挡，并自动注入毛玻璃底衬、柔化暗角与重排避让。

---

## 构建与快速上手

```bash
# 构建 Lite 档纯 CPU 单二进制（1.00 MB）
cargo build --profile release-lite

# 构建正式 GPU 加速档单二进制（1.96 MB，含 wgpu）
cargo build --profile release-full --features gpu

# 单张出图（支持 PNG / JPG / WebP / SVG）
./target/release-lite/vernis render examples/posters/01_tech_launch_og.vrn -o poster.png

# 50 张并发批量出图 + 自动生成 5×10 拼版预览图
./target/release-lite/vernis batch examples/posters/05_batch_marketing_template.vrn \
  --data examples/posters/campaigns_50.json \
  --out-dir out/batch --format jpg --quality 90 \
  --contact-sheet out/sheet.png --cols 5

# 视觉审计 + 自动修复并导出修复前后对比图
./target/release-lite/vernis eval examples/posters/06_autofix_demo.vrn \
  --autofix --render out/fixed.png --before-after out/before_after.png

# 运行 4K / 8K GPU vs CPU 算子微基准测试
./target/release-full/vernis bench
./target/release-full/vernis bench --8k
```

---

## MCP 接入配置（AI 智能体闭环）

在 Claude Desktop、Cursor 或 Antigravity 的 MCP 配置中添加：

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

更多 `.vrn` 语法细节与全部属性列表请查阅 [`DSL_REFERENCE.md`](DSL_REFERENCE.md)。

---

## 零警告测试与质量门禁

```bash
RUSTFLAGS="-D warnings" cargo test --release
RUSTFLAGS="-D warnings" cargo test --release --features gpu
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --features gpu -- -D warnings
```

---

## 开源协议

MIT License.
