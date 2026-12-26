# Vernis

**World-Class AI-Native Headless Layer & Poster Design Compositing Engine in Pure Rust**

[English](README.md) · [简体中文](README_CN.md) · [DSL Reference](DSL_REFERENCE.md) · [Benchmark Report](BENCHMARK_REPORT.md) · [Competitor Analysis](COMPETITOR_ANALYSIS.md) · [Iteration Log](ITERATION_LOG.md)

---

**Vernis** replaces both clunky, typography-weak **ImageMagick** pipelines and bloated **400 MB–1.5 GB Headless Chromium** screenshot stacks with a single **1.00 MB** zero-dependency Rust binary (or **1.96 MB** with optional `wgpu` Metal/Vulkan/DX12 GPU acceleration).

Designed from the ground up for **AI design agents and high-throughput visual pipelines**, Vernis unifies Figma/CSS Flexbox & Grid layout, mixed CJK + Latin OpenType variable typography, 24 Photoshop & Porter-Duff blend modes, true Backdrop Blur (frosted glass), multi-layer soft shadows, cinema 3D LUT color grading, a human- & LLM-friendly `.vrn` Pipeline DSL, a **Slim 5-Tool MCP Server**, and an autonomous **`eval --autofix`** pixel visual auditor.

---

## Why Vernis? (Same-Machine Benchmarks)

Measured on **Apple MacBook Pro M5 (10-core, 24 GB RAM, macOS)** against **ImageMagick 7.1.2-38** and **Headless Google Chrome** rendering identical 1200×630 posters ([full report](BENCHMARK_REPORT.md), [reproducible script](benchmarks/run_benchmarks.py)):

![Vernis Same-Machine Benchmark Comparison](examples/outputs/benchmark_comparison.png)

| Metric | **Vernis Lite** (`release-lite`) | **Vernis Full GPU** (`release-full`) | **ImageMagick 7** | **Headless Chrome** | **Vernis Advantage** |
| :--- | ---: | ---: | ---: | ---: | :--- |
| **Single Binary / Install Size** | **1.00 MB** | **1.96 MB** | 30.0 MB (+ delegates) | 1,504.4 MB (~400 MB Playwright) | **30×–1,500× smaller** |
| **Cold Start Latency** | **2.23 ms** | 14.85 ms | 4.65 ms | 489.93 ms | **220× faster than Chrome** |
| **Single 1200×630 Poster** | **145.0 ms** (JPG) / **209.9 ms** (PNG) | 227.2 ms (PNG) | 3,814.9 ms | 719.2 ms | **18–26× faster than IM · 3.4–5.0× faster than Chrome** |
| **Peak RSS (Single Poster)** | **22.7 MB** | **38.6 MB** | 91.8 MB | 207.5 MB | **4.0× lower than IM · 9.1× lower than Chrome** |
| **50-Poster Batch (1200×630)** | **1.44 s** (JPG, `34.6 img/s`) / **1.93 s** (PNG, `25.9 img/s`) | — | 32.41 s (`1.5 img/s`) | 21.12 s (`2.37 img/s`) | **16.8–22.4× faster than IM · 10.9–14.6× faster than Chrome** |
| **4K / 8K Heavy GPU Pipeline** | 222.1 ms (4K) / 908.4 ms (8K) | **86.9 ms** (4K) / **289.7 ms** (8K) | — | — | **2.6× (4K) · 3.1× (8K) Metal `wgpu` speedup (6.8× LUT)** |

---

## Commercial-Grade Visual Gallery

Every poster below is generated **100% headlessly by Vernis** from declarative `.vrn` files — zero Chromium, zero Figma API, zero Photoshop — and verified to score **100/100 PASS** on `vernis eval`.

### 1. Tech Launch OG Card (`1200×630` — Frosted Glass, Aurora Mesh & Continuous Sparkline)
> Source: [`examples/posters/01_tech_launch_og.vrn`](examples/posters/01_tech_launch_og.vrn) · Exported in PNG, JPEG, WebP & SVG

![Tech Launch OG Card](examples/outputs/01_tech_launch_og.png)

### 2. Luxury E-Commerce Product Poster (`1080×1440` — Studio Rim Lighting, Brushed Titanium & CJK/Latin Editorial)
> Source: [`examples/posters/02_ecommerce_product.vrn`](examples/posters/02_ecommerce_product.vrn)

![Luxury E-Commerce Product Poster](examples/outputs/02_ecommerce_product.png)

### 3. Editorial Podcast / Vinyl Album Cover (`1400×1400` — Conic Vinyl Sheen, 3D LUT & Film Grain)
> Source: [`examples/posters/03_podcast_album_cover.vrn`](examples/posters/03_podcast_album_cover.vrn)

![Podcast Album Cover](examples/outputs/03_podcast_album_cover.png)

### 4. App Store Titanium Phone Mockup Showcase (`1080×2200` — Overlapping Frosted Callouts & 44 Audited Text Nodes)
> Source: [`examples/posters/04_appstore_mockup.vrn`](examples/posters/04_appstore_mockup.vrn)

![App Store Phone Mockup Showcase](examples/outputs/04_appstore_mockup.png)

### 5. 50-Image Data-Driven Multilingual Batch Stress Test (`1.44 s` JPG / `1.93 s` PNG across 10 cores)
> Template: [`examples/posters/05_batch_marketing_template.vrn`](examples/posters/05_batch_marketing_template.vrn) · Dataset: [`examples/posters/campaigns_50.json`](examples/posters/campaigns_50.json)

![50-Poster Batch Contact Sheet](examples/outputs/05_batch_50_contact_sheet.png)

### 6. Autonomous AI Visual Audit & Self-Healing (`vernis eval --autofix`: `20/100 FAIL` → `100/100 PASS`)
> Left: Broken poster with subject/face occlusion, low WCAG contrast, text overflow, and canvas clipping. Right: Auto-fixed in 2 passes with frosted backdrop scrims, subject avoidance, and optical reflow. Source: [`examples/posters/06_autofix_demo.vrn`](examples/posters/06_autofix_demo.vrn)

![Autofix Before and After Comparison](examples/outputs/06_autofix_before_after.png)

### 7. 4K UHD Keynote Poster (`3840×2160` — Giant 120–150px GPU Blur + Tetrahedral 3D LUT)
> Source: [`examples/posters/07_4k_keynote_poster.vrn`](examples/posters/07_4k_keynote_poster.vrn)

![4K UHD Keynote Poster](examples/outputs/07_4k_keynote_poster.jpg)

---

## Core Capabilities

| Subsystem | What Vernis Ships Out of the Box |
| :--- | :--- |
| **Layout Engine** | Flexbox (`flex-row`, `flex-col`, `wrap`, `grow`, `shrink`, `justify`, `align`, `gap`), CSS Grid (`px`/`%`/`fr`/`auto`/`repeat`, `col-span`, `row-span`), 9-point Anchor positioning, intrinsic text measurement |
| **2D Vector & Paint** | Analytical area-coverage AA rasterizer, Apple/Figma continuous corner smoothing (`smooth: 0.6`), full SVG `d="..."` paths (incl. elliptical arcs `A/a`), continuous dual-contour curved strokes (caps/joins/dashes), Solid / Linear / Radial / Conic / Aurora Mesh gradients with Jimenez IGN dithering, DotGrid & LineGrid |
| **Typography** | Pure-Rust `ttf-parser` with zero-copy OS `mmap` font collections (`.ttf`/`.otf`/`.ttc`), OpenType Variable Fonts (`wght`), automatic CJK + Latin per-character fallback, Kinsoku line breaking, kerning, tracking, gradient text fills, text strokes, multi-layer text shadows, `max-lines` + ellipsis overflow telemetry |
| **Layer Tree & Compositing** | Unlimited nesting, Apple Silicon `aarch64` NEON SIMD SourceOver + multi-core thread bands, 24 Porter-Duff & Photoshop blend modes (incl. `Multiply`, `Screen`, `Overlay`, `SoftLight`, `ColorDodge`, `PlusLighter`, `Hue`/`Saturation`/`Color`/`Luminosity`), clipping paths, alpha & luminance masks, unified affine container transforms |
| **Filters & Optical FX** | O(1)-per-pixel Kovesi 3-pass Gaussian blur + cache-blocked parallel transpose, **True Backdrop Blur (Frosted Glass)** with edge clamping, vibrancy boost & micro-grain, multi-layer Drop & Inner Shadows with morphological spread |
| **Cinema Color Grading** | Adobe / DaVinci Resolve `.cube` 3D LUT loader with tetrahedral interpolation, 6 curated built-in LUT presets (`kodak-portra`, `cinestill-800t`, `teal-orange`, `fuji-velvia`, `editorial-matte`, `noir-silver`), Exposure, Contrast, Photoshop Levels, Temp/Tint, Vibrance, Saturation, Duotone, Vignette, midtone-weighted Film Grain |
| **Codecs** | Zero-bloat PNG (`miniz_oxide`), JPEG (`jpeg-encoder` + `zune-jpeg`), WebP (`image-webp`), and clean Vector SVG export |
| **Optional `wgpu` GPU Tier** | Compile with `--features gpu` for Metal/Vulkan/DX12 WGSL compute shaders accelerating 4K/8K Aurora Mesh, giant Gaussian blur, and 3D LUT + Vignette + Film Grain pipelines (`--backend auto\|cpu\|gpu`) |
| **AI-Native Closed Loop** | Declarative `.vrn` Pipeline DSL (`$vars`, `{{param \| default}}`, `@style`, `\|> grade`), Slim 5-Tool JSON-RPC 2.0 MCP Server, and pixel-accurate `eval --autofix` visual auditor |

---

## Building Both Tiers

```bash
# 1. Lite Tier (Pure CPU + Multi-Core NEON SIMD — 1.00 MB single binary)
cargo build --profile release-lite
./target/release-lite/vernis --version

# 2. Full GPU Tier (Adds wgpu Metal/Vulkan/DX12 compute shaders — 1.96 MB single binary)
cargo build --profile release-full --features gpu
./target/release-full/vernis --version
```

---

## Quick Start CLI

```bash
# Render a poster to PNG, JPEG, WebP, or SVG
vernis render examples/posters/01_tech_launch_og.vrn -o out.png
vernis render examples/posters/01_tech_launch_og.vrn -o out.jpg --quality 92
vernis render examples/posters/01_tech_launch_og.vrn -o out.webp
vernis render examples/posters/01_tech_launch_og.vrn -o out.svg

# Inject template parameters at render time
vernis render examples/posters/05_batch_marketing_template.vrn \
  -p title="Launch Week" -p accent="#38BDF8" -o promo.png

# Force GPU or CPU backend (Full GPU binary)
vernis render examples/posters/07_4k_keynote_poster.vrn --backend gpu -o keynote_4k.jpg

# High-throughput multi-core batch rendering + automatic contact sheet
vernis batch examples/posters/05_batch_marketing_template.vrn \
  --data examples/posters/campaigns_50.json \
  --out-dir out/batch --format jpg --quality 90 \
  --contact-sheet out/contact_sheet.png --cols 5

# Pixel-accurate AI Visual Audit + Autonomous Self-Healing
vernis eval examples/posters/06_autofix_demo.vrn --json
vernis eval examples/posters/06_autofix_demo.vrn --autofix \
  --render out/fixed.png --before-after out/comparison.png

# Inspect system fonts, LUT presets, or resolved scene layout rects
vernis inspect fonts pingfang
vernis inspect lut kodak-portra
vernis inspect scene examples/posters/01_tech_launch_og.vrn

# Run built-in warm 4K / 8K CPU vs GPU kernel microbenchmark
vernis bench
vernis bench --8k
```

---

## `.vrn` Pipeline DSL Example

```vrn
$accent = {{accent | "#38BDF8"}};

@style glass_card {
  radius: 28;
  smooth: 0.6;
  fill: linear(145deg, rgba(255,255,255,0.13), rgba(255,255,255,0.03));
  stroke: 1.5 inside linear(145deg, rgba(255,255,255,0.45), rgba(255,255,255,0.06));
  backdrop-blur: 28 saturate(1.45) brightness(1.04) noise(0.02);
  shadow: 0 28 64 rgba(0,0,0,0.48);
}

canvas 1200x630 {
  bg: mesh(#060812, (0.18 0.28 0.55 alpha($accent, 0.42)), (0.85 0.72 0.58 rgba(139,92,246,0.38)));
  display: flex-col;
  padding: 56;
  justify: space-between;
  |> grade {
    lut: "kodak-portra" 0.35;
    vignette: 0.35 0.62 0.45 #03050C;
    grain: 0.025 1.0 mono;
  }

  frame#hero use(glass_card) {
    padding: 40;
    display: flex-col;
    gap: 16;

    text#title {{title | "Vernis Engine"}} {
      font: "display" 64 800;
      tracking: -1.8;
      fill: linear(95deg, #FFFFFF, $accent);
    }
    text#sub {{subtitle | "1.00 MB AI-Native Headless Poster Compositor"}} {
      font: "sans" 22 400;
      fill: rgba(226,232,240,0.88);
    }
  }
}
```

See the complete grammar, all 24 blend modes, paint types, and grading parameters in [`DSL_REFERENCE.md`](DSL_REFERENCE.md).

---

## Slim 5-Tool MCP Server (`vernis mcp`)

Vernis embeds a zero-dependency JSON-RPC 2.0 MCP server over `stdio` exposing exactly **5 focused tools** so AI agents can design, visually audit, autofix, and batch-render posters without wasting context tokens:

| Tool | Purpose |
| :--- | :--- |
| `vernis_render` | Render inline `.vrn` DSL or file path with optional `params` to PNG/JPEG/WebP/SVG |
| `vernis_eval` | Pixel-accurate visual audit (WCAG 2.1 contrast, text truncation, OOB, overlap, face/subject occlusion) with optional multi-pass `autofix` |
| `vernis_batch` | Multi-core batch template rendering over JSON/JSONL/CSV datasets + contact sheet |
| `vernis_inspect` | Inspect discovered system/CJK/variable fonts, `.cube`/preset 3D LUTs, or scene bounding boxes |
| `vernis_dsl_guide` | Concise `.vrn` grammar and starter templates (`og`, `product`, `podcast`, `mockup`, `grammar`) |

Add to any MCP-compatible client (Claude Desktop, Cursor, Antigravity, etc.):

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

---

## Architecture Overview

```text
src/
├── main.rs            # Zero-dep CLI (render, batch, eval, inspect, mcp, bench)
├── lib.rs             # Public library API & crate exports
├── error.rs           # Unified Result & VernisError types
├── color.rs           # sRGB / Linear / OKLCH / HSL / WCAG 2.1 luminance & contrast
├── canvas.rs          # Premultiplied RGBA8 buffer, bicubic resize, std::thread::scope parallelism
├── simd.rs            # Apple Silicon aarch64 NEON 4px SourceOver SIMD + scalar fallback
├── transform.rs       # 2D Affine matrix math
├── vector.rs          # Analytical area-coverage AA rasterizer, squircles, SVG path parser, dual-contour stroker
├── paint.rs           # Solid, Linear/Radial/Conic/Mesh gradients + IGN dithering, ImagePattern, Dot/LineGrid
├── blend.rs           # 24 Porter-Duff, Photoshop separable & HSL blend modes + alpha/luminance masks
├── filter.rs          # Kovesi O(1) 3-pass Gaussian blur, cache-blocked transpose, True Backdrop Blur, soft shadows
├── grading.rs         # .cube 3D LUT tetrahedral engine, 6 presets, Levels, Vibrance, Vignette, Film Grain
├── font.rs            # ttf-parser + RAII zero-copy Unix mmap font collections, variable wght, cached glyphs
├── text.rs            # CJK + Latin fallback, Kinsoku line breaking, truncation telemetry, gradient/stroked text
├── layout.rs          # Flexbox, CSS Grid, 9-point Anchor layout & intrinsic text sizing
├── scene.rs           # Full layer-tree compositor, tight-ROI blur isolation, affine group warping
├── eval.rs            # Pixel-accurate WCAG auditor, YCbCr face/subject occlusion detector, multi-pass autofix
├── batch.rs           # 10-core shared-cache parallel batch engine + contact sheet builder
├── mcp.rs             # Zero-dep JSON-RPC 2.0 Slim 5-Tool MCP stdio server
├── gpu/mod.rs         # Optional wgpu 24 headless Metal/Vulkan/DX12 WGSL compute acceleration
├── codec/             # Pure-Rust PNG (miniz_oxide), JPEG, WebP, and Vector SVG exporter
└── dsl/               # Pipeline .vrn DSL parser, zero-dep RFC 8259 JSON & RFC 4180 CSV/JSONL loaders
```

---

## Verification & Testing

```bash
# Zero-warning CPU test suite (unit + end-to-end integration + 100/100 poster regression gates)
RUSTFLAGS="-D warnings" cargo test --release

# Zero-warning GPU parity + full test suite
RUSTFLAGS="-D warnings" cargo test --release --features gpu

# Strict Clippy lint gate across both tiers
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --features gpu -- -D warnings
```

---

## License

MIT License.
