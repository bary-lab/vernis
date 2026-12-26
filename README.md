# Vernis 3

**World-Class AI-Native Headless Layer & Poster Design Compositing Engine in Pure Rust**

[English](README.md) · [简体中文](README_CN.md) · [DSL Reference](DSL_REFERENCE.md) · [Benchmark Report](BENCHMARK_REPORT.md) · [Competitor Analysis](COMPETITOR_ANALYSIS.md) · [Iteration Log](ITERATION_LOG.md)

---

**Vernis** replaces both clunky, typography-weak **ImageMagick** pipelines and bloated **400 MB–1.5 GB Headless Chromium** screenshot stacks with a single **1.05 MB** zero-dependency Rust binary (or **2.01 MB** with optional `wgpu` Metal/Vulkan/DX12 GPU acceleration).

Designed from the ground up for **AI design agents and high-throughput studio pipelines**, Vernis 3 unifies Figma/CSS Flexbox & Grid layout, **3D perspective projective transforms with optical specular sheen**, mixed CJK + Latin OpenType variable typography with **vector curved arc text** and **rich inline spans**, 24 Photoshop & Porter-Duff blend modes, true Backdrop Blur (frosted glass), cinema optical FX (**bloom/halation**, **chromatic aberration**, **unsharp mask**, **3-way color wheels**, **3D `.cube` LUTs**), procedural studio textures (**brushed metal**, **halftone**, **cotton paper grain**), **ISO QR codes**, **multi-shape SVG icon import**, a **Slim 5-Tool MCP Server**, and an autonomous **`eval --autofix`** pixel visual auditor.

---

## Why Vernis? (Same-Machine Benchmarks)

Measured on **Apple MacBook Pro M5 (10-core, 24 GB RAM, macOS)** against **ImageMagick 7.1.2-38** and **Headless Google Chrome** rendering 1200×630 posters ([full report](BENCHMARK_REPORT.md), [reproducible script](benchmarks/run_benchmarks.py)):

![Vernis Same-Machine Benchmark Comparison](examples/outputs/benchmark_comparison.png)

| Metric | **Vernis Lite** (`release-lite`) | **Vernis Full GPU** (`release-full`) | **ImageMagick 7** | **Headless Chrome** | **Vernis Advantage** |
| :--- | ---: | ---: | ---: | ---: | :--- |
| **Single Binary / Install Size** | **1.05 MB** | **2.01 MB** | 30.0 MB (+ delegates) | 1,504.4 MB (~400 MB Playwright) | **29×–1,430× smaller** |
| **Cold Start Latency** | **1.98 ms** | 29.49 ms | 6.17 ms | 538.95 ms | **272× faster than Chrome** |
| **Single 1200×630 Poster** | **96.4 ms** (JPG) / **113.3 ms** (PNG) | **123.9 ms** (PNG) | 3,156.8 ms | 1,071.4 ms (min 720 ms) | **28–33× faster than IM · 9.5–11.1× faster than Chrome** |
| **Peak RSS (Single Poster)** | **28.4 MB** | **33.0 MB** | 91.8 MB | 208.1 MB | **3.2× lower than IM · 7.3× lower than Chrome** |
| **50-Poster Batch (1200×630)** | **0.96 s** (JPG, `52.0 img/s`) / **1.17 s** (PNG, `42.6 img/s`) | — | 23.62 s (`2.1 img/s`) | 14.93 s (`3.35 img/s`) | **20–25× faster than IM · 12.7–15.5× faster than Chrome** |
| **4K / 8K Heavy GPU Pipeline** | 204.4 ms (4K) / 442.0 ms (8K) | **38.0 ms** (4K) / **98.9 ms** (8K) | — | — | **5.4× (4K) · 4.5× (8K) Metal `wgpu` speedup (8.9× LUT)** |

---

## Commercial-Grade Visual Gallery

Every poster below is generated **100% headlessly by Vernis** from declarative `.vrn` files — zero Chromium, zero Figma API, zero Photoshop — and verified to score **100/100 PASS** on `vernis eval`.

### 1. Tech Launch OG Card (`1200×630` — 3D Perspective Liquid Glass, Optical Bloom, SVG Icons & Rich Spans)
> Source: [`examples/posters/01_tech_launch_og.vrn`](examples/posters/01_tech_launch_og.vrn) · Exported in PNG, JPEG, WebP & SVG

![Tech Launch OG Card](examples/outputs/01_tech_launch_og.png)

### 2. Luxury E-Commerce Product Poster (`1200×1600` — Brushed Titanium Texture, Curved Watch-Dial Seal & Scannable QR)
> Source: [`examples/posters/02_ecommerce_product.vrn`](examples/posters/02_ecommerce_product.vrn)

![Luxury E-Commerce Product Poster](examples/outputs/02_ecommerce_product.png)

### 3. Editorial Podcast / Vinyl Album Cover (`1400×1400` — Curved Vinyl Label, Halation Bloom, 3D LUT & Halftone)
> Source: [`examples/posters/03_podcast_album_cover.vrn`](examples/posters/03_podcast_album_cover.vrn)

![Podcast Album Cover](examples/outputs/03_podcast_album_cover.png)

### 4. App Store Brushed-Titanium Phone Showcase (`1242×2400` — Vector SVG UI Icons, OLED Glare & Frosted Callouts)
> Source: [`examples/posters/04_appstore_mockup.vrn`](examples/posters/04_appstore_mockup.vrn)

![App Store Phone Mockup Showcase](examples/outputs/04_appstore_mockup.png)

### 5. Swiss Museum & Architecture Exhibition Poster (`1200×1600` — Cotton Paper, Multiply Halftone, 3D Frosted Pass, Curved Seal & QR Ticket)
> Source: [`examples/posters/08_swiss_exhibition_3d.vrn`](examples/posters/08_swiss_exhibition_3d.vrn)

![Swiss Museum Exhibition Poster](examples/outputs/08_swiss_exhibition_3d.png)

### 6. 50-Image Data-Driven Multilingual Batch Stress Test (`0.96 s` JPG `52 img/s` / `1.17 s` PNG across 10 cores)
> Template: [`examples/posters/05_batch_marketing_template.vrn`](examples/posters/05_batch_marketing_template.vrn) · Dataset: [`examples/posters/campaigns_50.json`](examples/posters/campaigns_50.json)

![50-Poster Batch Contact Sheet](examples/outputs/05_batch_50_contact_sheet.png)

### 7. Autonomous AI Visual Audit & Self-Healing (`vernis eval --autofix`: `20/100 FAIL` → `100/100 PASS`)
> Left: Broken poster with subject/face occlusion, low WCAG contrast, text overflow, and canvas clipping. Right: Auto-fixed in 2 passes with frosted backdrop scrims, subject avoidance, and optical reflow. Source: [`examples/posters/06_autofix_demo.vrn`](examples/posters/06_autofix_demo.vrn)

![Autofix Before and After Comparison](examples/outputs/06_autofix_before_after.png)

### 8. 4K UHD Keynote Poster (`3840×2160` — Giant 120–150px Metal GPU Pyramid Blur + Tetrahedral 3D LUT)
> Source: [`examples/posters/07_4k_keynote_poster.vrn`](examples/posters/07_4k_keynote_poster.vrn)

![4K UHD Keynote Poster](examples/outputs/07_4k_keynote_poster.jpg)

---

## Core Capabilities

| Subsystem | What Vernis 3 Ships Out of the Box |
| :--- | :--- |
| **Layout Engine** | Flexbox (`flex-row`, `flex-col`, `wrap`, `grow`, `shrink`, `justify`, `align`, `gap`), CSS Grid (`px`/`%`/`fr`/`auto`/`repeat`, `col-span`, `row-span`), 9-point Anchor positioning, intrinsic text measurement |
| **2D Vector, 3D Perspective & Primitives** | Analytical area-coverage AA rasterizer, Apple/Figma squircles (`smooth: 0.6`), full SVG `d="..."` paths (incl. elliptical arcs), continuous dual-contour curved strokes, **3×3 projective 3D perspective (`rotate-x`, `rotate-y`, `perspective`, `sheen`)** with 3D-warped backdrop blur, **pure-Rust ISO/IEC 18004 QR codes (`qr`)**, and **multi-shape SVG icon importer (`svg`)** |
| **Studio Paints & Textures** | Solid, Linear / Radial / Conic / Aurora Mesh gradients with Jimenez IGN dithering, ImagePattern, DotGrid, LineGrid, plus procedural **`brushed-metal`**, **`halftone`**, **`paper-grain`**, and **`scanlines`** |
| **Typography** | Pure-Rust `ttf-parser` with zero-copy OS `mmap` font collections (`.ttf`/`.otf`/`.ttc`), OpenType Variable Fonts (`wght`), automatic CJK + Latin per-character fallback, Kinsoku line breaking, **vector circular/arc curved typography (`arc-radius`, `arc-angle`, `arc-inside`)**, **rich inline spans (`rich: true`, `**bold**`, `[#HEX bold 1.2x text]`)**, gradient/stroked/shadowed text, `max-lines` + ellipsis overflow telemetry |
| **Compositing & Filters** | Apple Silicon `aarch64` NEON SIMD (`SourceOver`, translucent `SourceOver`, exact `Screen`, `PlusLighter`, masked solid fills & masked lerp), 24 Porter-Duff & Photoshop blend modes, clipping paths (tight-ROI sub-canvas), alpha/luminance masks, 2-transpose O(1) Kovesi Gaussian blur, **True Backdrop Blur (Frosted Glass)**, multi-layer Drop & Inner Shadows |
| **Cinema Grading & Optical FX** | Adobe / DaVinci `.cube` 3D LUT tetrahedral engine + 6 curated presets (`kodak-portra`, `cinestill-800t`, `teal-orange`, `fuji-velvia`, `editorial-matte`, `noir-silver`), **Cinema Bloom / Halation**, **Radial Chromatic Aberration**, **Unsharp Mask Sharpen**, **3-Way Shadows/Highlights Color Wheels**, Levels, Vibrance, Duotone, Vignette, midtone Film Grain |
| **Optional `wgpu` GPU Tier** | `--features gpu` enables Metal/Vulkan/DX12 WGSL compute shaders with **Multi-Scale Gaussian Pyramid Blur** & **Persistent Buffer Pooling** (`38.0 ms` at 4K UHD, `98.9 ms` at 8K UHD; smart `>= 2.5 MP` auto dispatch) |
| **Codecs** | Pure-Rust parallel-filtered PNG (`miniz_oxide`), JPEG (`jpeg-encoder` + `zune-jpeg`), WebP (`image-webp`), and clean Vector SVG export |
| **AI-Native Closed Loop** | Declarative `.vrn` Pipeline DSL, **Slim 5-Tool MCP Server (`vernis mcp`)**, and pixel-accurate **`eval --autofix`** (exact projected-quad WCAG contrast, curved-arc ring contrast, QR scannability, truncation, OOB, overlap, YCbCr face/subject occlusion) |

---

## Building Both Tiers

```bash
# 1. Lite Tier (Pure CPU + Multi-Core NEON SIMD — 1.05 MB single binary)
cargo build --profile release-lite
./target/release-lite/vernis --version

# 2. Full GPU Tier (Adds wgpu Metal/Vulkan/DX12 pyramid compute shaders — 2.01 MB single binary)
cargo build --profile release-full --features gpu
./target/release-full/vernis --version
```

---

## Quick Start CLI

```bash
# Render a poster to PNG, JPEG, WebP, or SVG
vernis render examples/posters/01_tech_launch_og.vrn -o out.png
vernis render examples/posters/08_swiss_exhibition_3d.vrn -o exhibition.png
vernis render examples/posters/01_tech_launch_og.vrn -o out.svg

# Inject template parameters or pick compute backend
vernis render examples/posters/07_4k_keynote_poster.vrn --backend gpu -o keynote_4k.jpg

# Sub-second 50-poster multi-core batch rendering + contact sheet (0.96s JPG / 1.17s PNG)
vernis batch examples/posters/05_batch_marketing_template.vrn \
  --data examples/posters/campaigns_50.json \
  --out-dir out/batch --format jpg --quality 90 \
  --contact-sheet out/contact_sheet.png --cols 5

# Pixel-accurate AI Visual Audit + Autonomous Self-Healing
vernis eval examples/posters/06_autofix_demo.vrn --autofix \
  --render out/fixed.png --before-after out/comparison.png

# Inspect system fonts, LUT presets, or resolved scene layout rects
vernis inspect fonts pingfang
vernis inspect lut kodak-portra
vernis inspect scene examples/posters/08_swiss_exhibition_3d.vrn

# Run built-in warm 4K / 8K CPU vs GPU kernel microbenchmark
vernis bench
vernis bench --8k
```

---

## Slim 5-Tool MCP Server (`vernis mcp`)

Vernis embeds a zero-dependency JSON-RPC 2.0 MCP server over `stdio` exposing exactly **5 focused tools**: `vernis_render`, `vernis_eval`, `vernis_batch`, `vernis_inspect`, and `vernis_dsl_guide`.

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

See the complete `.vrn` grammar in [`DSL_REFERENCE.md`](DSL_REFERENCE.md).

---

## Verification & Testing

```bash
RUSTFLAGS="-D warnings" cargo test --release
RUSTFLAGS="-D warnings" cargo test --release --features gpu
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --features gpu -- -D warnings
```

---

## License

MIT License.
