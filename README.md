# Vernis 4.4

[![CI](https://github.com/bary-lab/vernis/actions/workflows/ci.yml/badge.svg)](https://github.com/bary-lab/vernis/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/bary-lab/vernis)](https://github.com/bary-lab/vernis/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

**World-Class AI-Native Headless Layer, 3D PBR, Animated APNG/GIF89a, Data-Viz Charts, HTML/CSS Importer, Print Prepress & Live Studio Engine in Pure Rust**

[English](README.md) · [简体中文](README_CN.md) · [DSL Reference](DSL_REFERENCE.md) · [Benchmark Report](BENCHMARK_REPORT.md) · [Competitor Analysis](COMPETITOR_ANALYSIS.md) · [Iteration Log](ITERATION_LOG.md)

---

**Vernis** replaces clunky **ImageMagick** pipelines, **400 MB–1.5 GB Headless Chromium / Satori** stacks, and manual Figma/InDesign resizing workflows with a single **1.30 MiB** zero-dependency Rust binary (or **2.26 MiB** with optional `wgpu` Metal/Vulkan/DX12 GPU acceleration) — shipping with one-command verified installers and 3-OS CI across **macOS arm64**, **Linux x86_64**, and **Windows x86_64**.

Designed from the ground up for **AI design agents and commercial agency studios**, Vernis 4.4 unifies Figma/CSS Flexbox & Grid layout, **pure-Rust animated APNG & GIF89a teaser cards (`vernis animate --fx orbit|shimmer|pulse|aurora`)** with storyboard sheets, **WCAG 2.1 AA perceptual auto-harmony palettes (`@palette #HEX mode=dark|light`)**, **native rich `markdown` cards**, a **zero-dep HTML + CSS Flexbox/Grid Importer (`vernis import-html`)**, **6 built-in commercial starter templates (`vernis init`)**, a **Print Prepress CMYK Gamut & Ink-Limit Auditor (`vernis eval --print`)**, **first-class native vector Data-Viz charts (`chart bar|donut|sparkline|ring`)**, **W3C Design Tokens / Figma Variables JSON import (`@tokens` / `--tokens`)**, a **zero-dep live hot-reload browser Studio IDE (`vernis studio`)**, **single- and multi-page print-ready PDF 1.7 export**, **HiDPI Retina scaling (`--scale 2/3`)**, **multi-size responsive campaign kits (`vernis kit`)**, **multi-core 3D PBR raymarched studio sculptures**, **Apple Liquid Glass refraction (`refract`)**, mixed CJK + Latin OpenType variable typography, **Slim 5-Tool MCP Server**, and **`eval --autofix`**.

---

## Why Vernis? (Same-Machine Benchmarks)

Measured on **Apple MacBook Pro M5 (10-core, 24 GB RAM, macOS)** against **ImageMagick 7.1.2-38** and **Headless Google Chrome** ([full report](BENCHMARK_REPORT.md), [reproducible script](benchmarks/run_benchmarks.py)):

![Vernis Same-Machine Benchmark Comparison](examples/outputs/benchmark_comparison.png)

| Metric | **Vernis Lite** (`release-lite`) | **Vernis Full GPU** (`release-full`) | **ImageMagick 7** | **Headless Chrome** | **Vernis Advantage** |
| :--- | ---: | ---: | ---: | ---: | :--- |
| **Single Binary / Install Size** | **1.08 MB** | **2.04 MB** | 30.0 MB (+ delegates) | 1,504.4 MB (~400 MB Playwright) | **28×–1,393× smaller** |
| **Cold Start Latency** | **1.98 ms** | **15.62 ms** | 5.31 ms | 604.06 ms | **305× faster than Chrome** |
| **Single 1200×630 Poster** | **467.2 ms** *(3D PBR + Silk + Refract)* | **464.8 ms** *(PNG)* | 3,358.9 ms *(flat 2D)* | 712.3 ms *(flat HTML)* | **7.2× faster than IM · 1.5× faster than Chrome** |
| **Peak RSS (Single Poster)** | **23.7 MB** | **28.3 MB** | 91.8 MB | 207.4 MB | **3.9× lower than IM · 8.8× lower than Chrome** |
| **50-Poster Batch (1200×630)** | **1.64 s** (JPG, `30.4 img/s`) / **1.86 s** (PNG, `26.9 img/s`) | — | 26.72 s (`1.9 img/s`) | 22.62 s (`2.21 img/s`) | **14–16× faster than IM · 12–14× faster than Chrome** |
| **4K / 8K Heavy GPU Pipeline** | 156.6 ms (4K) / 456.4 ms (8K) | **44.1 ms** (4K) / **116.3 ms** (8K) | — | — | **3.6× (4K) · 3.9× (8K) Metal `wgpu` speedup (6.5× LUT)** |

---

## Agency-Grade Commercial Visual Gallery

Every poster below is rendered **100% headlessly by Vernis** from declarative `.vrn` text files — zero Blender, zero Chromium, zero Figma API, zero Photoshop — visually inspected pixel-by-pixel, and verified to score **100/100 PASS** on `vernis eval`.

### 1. Tech Launch OG Hero (`1200×630` — 3D PBR Glass Torus Knot, Flowing Silk Waves, Liquid Glass `refract(16)`, Live RGB Bézier Curve & Code-128)
> Source: [`examples/posters/01_tech_launch_og.vrn`](examples/posters/01_tech_launch_og.vrn) · Exported in PNG, JPEG, WebP & SVG

![Tech Launch OG Card](examples/outputs/01_tech_launch_og.png)

### 2. Luxury Flagship Product Print Ad (`1200×1600` — 3D PBR Brushed-Titanium Headphones, Glossy Obsidian Mirror Reflection, Volumetric God-Rays, Acoustic Blueprint, Code-128 & ISO QR)
> Source: [`examples/posters/02_ecommerce_product.vrn`](examples/posters/02_ecommerce_product.vrn)

![Luxury E-Commerce Product Poster](examples/outputs/02_ecommerce_product.png)

### 3. Collector's Vinyl & Podcast Album Cover (`1400×1400` — 3D PBR Liquid-Mercury Sonic Orb, 10-Groove Iridescent Vinyl Disc, Curved Record Label, Oscilloscope, Code-128 & QR)
> Source: [`examples/posters/03_podcast_album_cover.vrn`](examples/posters/03_podcast_album_cover.vrn)

![Podcast Album Cover](examples/outputs/03_podcast_album_cover.png)

### 4. App Store Brushed-Titanium Pro Showcase (`1242×2400` — Live Embedded 3D Crystal-Rings Editor, RGB Curve, Histogram, 3D LUT Film-Strip & 3D Liquid Glass Callouts)
> Source: [`examples/posters/04_appstore_mockup.vrn`](examples/posters/04_appstore_mockup.vrn)

![App Store Phone Mockup Showcase](examples/outputs/04_appstore_mockup.png)

### 5. Swiss Museum & Architecture Biennale Poster (`1200×1600` — 3D PBR Brutalist Travertine & Glass Pavilion, Cotton Paper, Multiply Halftone, 3D Liquid Glass Pass, Barcode & QR Ticket)
> Source: [`examples/posters/08_swiss_exhibition_3d.vrn`](examples/posters/08_swiss_exhibition_3d.vrn)

![Swiss Museum Exhibition Poster](examples/outputs/08_swiss_exhibition_3d.png)

### 6. 50-Image Data-Driven Multilingual Batch Stress Test (`1.64 s` JPG `30.4 img/s` / `1.86 s` PNG — Liquid Glass, God-Rays, Sparklines, Per-Campaign Barcodes & QR)
> Template: [`examples/posters/05_batch_marketing_template.vrn`](examples/posters/05_batch_marketing_template.vrn) · Dataset: [`examples/posters/campaigns_50.json`](examples/posters/campaigns_50.json)

![50-Poster Batch Contact Sheet](examples/outputs/05_batch_50_contact_sheet.png)

### 7. Autonomous AI Visual Audit & Self-Healing (`vernis eval --autofix`: `20/100 FAIL` → `100/100 PASS`)
> Left: Broken poster with subject/face occlusion, low WCAG contrast, text overflow, and canvas clipping. Right: Auto-fixed in 2 passes with frosted backdrop scrims, subject avoidance, and optical reflow. Source: [`examples/posters/06_autofix_demo.vrn`](examples/posters/06_autofix_demo.vrn)

![Autofix Before and After Comparison](examples/outputs/06_autofix_before_after.png)

### 8. 4K UHD Keynote Poster (`3840×2160` — 1440px 3D PBR Torus Knot, 120px Liquid Glass Refraction, Giant GPU Blur & 4K Tetrahedral 3D LUT)
> Source: [`examples/posters/07_4k_keynote_poster.vrn`](examples/posters/07_4k_keynote_poster.vrn)

![4K UHD Keynote Poster](examples/outputs/07_4k_keynote_poster.jpg)

### 9. Multi-Platform Responsive Campaign Kit (`vernis kit` — 1 `.vrn` Template → 5 Aspect Ratios All `100/100 PASS`: OG, Twitter/X, YouTube, Xiaohongshu & IG Story)
> Template: [`examples/posters/09_responsive_social_kit.vrn`](examples/posters/09_responsive_social_kit.vrn)

![Multi-Platform Responsive Social Campaign Kit](examples/outputs/09_responsive_social_kit_sheet.png)

### 10. Fintech & AI Infrastructure Annual Infographic (`1200×1600` — W3C Design Tokens + Native `chart sparkline`, `bar`, `donut`, `ring` + Liquid Glass & 3D PBR)
> Source: [`examples/posters/10_fintech_infographic_charts.vrn`](examples/posters/10_fintech_infographic_charts.vrn) · Tokens: [`examples/tokens/fintech_brand.json`](examples/tokens/fintech_brand.json)

![Fintech Annual Infographic with Native Vector Charts](examples/outputs/10_fintech_infographic_charts.png)

### 11. Satori / Playwright HTML + CSS Drop-In Migration (`1200×630` — Zero-Dep `vernis import-html` → Native Flexbox, Grid, Gradients, Backdrop Blur & Inline SVGs, `73.2 ms` CPU, `100/100 PASS`)
> HTML Source: [`examples/html/satori_migration_card.html`](examples/html/satori_migration_card.html) → Generated DSL: [`examples/posters/11_html_migrated_og.vrn`](examples/posters/11_html_migrated_og.vrn)

![HTML and CSS Imported OG Card](examples/outputs/11_html_migrated_og.png)

### 12. Animated Product Hunt & README Launch Teaser (`1200×630` — `@palette #6366F1 mode=dark`, Native `markdown` Card, Liquid Glass & Seamless 360° 3D PBR Orbit APNG `1.42 MiB` + Storyboard Sheet, `100/100 PASS`)
> Source: [`examples/posters/12_animated_producthunt_card.vrn`](examples/posters/12_animated_producthunt_card.vrn) · Looping APNG: [`12_animated_producthunt_card.apng`](examples/outputs/12_animated_producthunt_card.apng) · Storyboard: [`12_animated_producthunt_sheet.png`](examples/outputs/12_animated_producthunt_sheet.png)

![Animated Product Hunt Launch Card](examples/outputs/12_animated_producthunt_card.png)

![Animation Storyboard Sheet](examples/outputs/12_animated_producthunt_sheet.png)

---

## Core Capabilities

| Subsystem | What Vernis 4.4 Ships Out of the Box |
| :--- | :--- |
| **3D PBR Raymarched Sculptures** | Pure-Rust multi-core SDF raymarcher (`sculpture`): 6 hero sculptures (`torus-knot`, `headphones`, `chrome-orb`, `prism-arch`, `crystal-rings`, `liquid-ribbon`), 5 linear-space PBR materials (`glass`, `titanium`, `chrome`, `obsidian-gold`, `ceramic`), GGX microfacet speculars, Schlick Fresnel iridescence, ACES filmic tone mapping, soft shadows, AO, 2×2 edge AA, and lossless `scale: 1 -1;` mirror floor reflections |
| **Generative Studio Shaders** | **`silk-waves`** (2-level Inigo Quilez domain-warped fBm), **`topography`** (gradient-normalized AA contour isolines), **`caustics`** (Voronoi refracted light filaments), **`ray-burst`** (seamless C∞ volumetric god-rays with incandescent core), **`bokeh`** (f/1.4 optical Fresnel orbs), plus **`brushed-metal`**, **`halftone`**, **`paper-grain`**, and **`scanlines`** |
| **Apple Liquid Glass Refraction** | **`backdrop-blur: R saturate(S) refract(N)`** — 2-pass Chamfer Euclidean bevel distance field, curved optical lens rim magnification, prismatic RGB chromatic dispersion, and directional Fresnel specular rim glints on any rounded rect, circle, squircle, or 3D-warped card |
| **Layout, 2D Vector & 3D Perspective** | Flexbox, CSS Grid, 9-point Anchor layout, analytical AA vector rasterizer, Apple squircles, SVG `d="..."` paths, **3×3 projective 3D perspective (`rotate-x`, `rotate-y`, `perspective`, `sheen`)**, **ISO/IEC 18004 QR codes (`qr`)**, **ISO/IEC 15417 Code-128B vector barcodes (`barcode`)**, and **multi-shape SVG icon import (`svg`)** |
| **Typography** | Zero-copy `mmap` OpenType collections (`.ttf`/`.otf`/`.ttc`), Variable Fonts (`wght`), CJK + Latin per-character fallback, Kinsoku wrapping, **vector circular/arc curved typography**, **rich inline spans (`rich: true`)**, gradient/stroked/shadowed text, overflow telemetry |
| **Compositing, Grading & GPU** | `aarch64` NEON SIMD, 24 Porter-Duff & Photoshop blend modes, tight-ROI clipping, alpha/luminance masks, 2-transpose Kovesi blur, `.cube` 3D LUT + 6 presets, **Bloom/Halation**, **Chromatic Aberration**, **Unsharp Mask**, **3-Way Color Wheels**, and optional `--features gpu` (`wgpu` Metal/Vulkan/DX12 pyramid compute shaders) |
| **Data-Viz Charts & Design Tokens** | First-class native vector **`chart bar`** (vertical/horizontal), **`chart donut`** (annular wedges), **`chart sparkline`** (Catmull-Rom cubic Bézier + area glow + peak dot), and **`chart ring`** (radial KPI arcs) across PNG/WebP/SVG/PDF; plus **W3C Design Tokens / Figma Variables JSON** (`@tokens "brand.json";` / `--tokens`) with `{alias.path}` resolution |
| **Codecs, Multi-Page PDF & Live Studio** | Pure-Rust PNG, JPEG, WebP, Vector SVG & **Single/Multi-Page Print-Ready PDF 1.7** (300 DPI Flate/DCT + `--bleed` + ISO `--crop-marks`, `vernis kit --pdf`, `vernis batch --pdf`), **HiDPI Retina `--scale 2/3`**, **`vernis kit`** responsive exporter, **Zero-Dep Live Hot-Reload Browser Studio (`vernis studio`)**, **Slim 5-Tool MCP Server**, and **`eval --autofix`** |
| **Migration, Templates & Print Prepress** | Zero-dep **HTML + CSS Flexbox/Grid Importer (`vernis import-html`)**, **6 curated `100/100` starter templates (`vernis init --template og\|product\|appstore\|infographic\|poster\|kit`)**, and **Print Prepress CMYK Auditor (`vernis eval --print`)** checking 300-DPI resolution, 3 mm safe-zone margins, `TAC <= 300%` rich-black ink limits, and `>= 6 pt` micro-text legibility |
| **Animation, Auto-Palette & Markdown** | Zero-dep **APNG** (dirty-rect delta `acTL`/`fcTL`/`fdAT`) & **GIF89a** (adaptive median-cut 256-color + Bayer dithering + LZW + `NETSCAPE2.0`) animation engine (`vernis animate --fx orbit\|shimmer\|pulse\|aurora --sheet`), perceptual OKLCH **`@palette #HEX mode=dark\|light`** WCAG 2.1 AA token synthesis, and native rich **`markdown`** card layers (`#`, `**bold**`, `*italic*`, `` `code` `` pills, `- bullets`) across PNG/WebP/SVG/PDF |

---

## One-Command Verified Install

Install prebuilt binaries with automatic **SHA-256 verification** against `SHA256SUMS.txt` into `~/.local/bin` (override via `VERNIS_INSTALL_DIR`):

```bash
# macOS (Apple Silicon arm64) & Linux (x86_64) — Full GPU tier (~2.26 MiB, default)
curl -fsSL https://raw.githubusercontent.com/bary-lab/vernis/main/install.sh | sh

# macOS & Linux — Lite CPU-only tier (~1.30 MiB, zero GPU deps)
curl -fsSL https://raw.githubusercontent.com/bary-lab/vernis/main/install.sh | sh -s -- --lite
```

```powershell
# Windows (x86_64 PowerShell) — Full GPU tier (default)
irm https://raw.githubusercontent.com/bary-lab/vernis/main/install.ps1 | iex

# Windows (x86_64 PowerShell) — Lite CPU-only tier
& ([scriptblock]::Create((irm https://raw.githubusercontent.com/bary-lab/vernis/main/install.ps1))) -Lite
```

Manual archive downloads (`.tar.gz` / `.zip` + `SHA256SUMS.txt`) are also available on [GitHub Releases](https://github.com/bary-lab/vernis/releases).

## Building Both Tiers from Source

```bash
# 1. Lite Tier (Pure CPU + Multi-Core NEON SIMD — 1.30 MiB single binary)
cargo build --profile release-lite --no-default-features
./target/release-lite/vernis --version

# 2. Full GPU Tier (Adds wgpu Metal/Vulkan/DX12 pyramid compute shaders — 2.26 MiB single binary)
cargo build --profile release-full --features gpu
./target/release-full/vernis --version
```

---

## Quick Start CLI

```bash
# Animate any .vrn poster into a seamless looping APNG or GIF89a + storyboard contact sheet
vernis animate examples/posters/12_animated_producthunt_card.vrn \
  -o teaser.apng --frames 12 --fps 12 --fx orbit --sheet storyboard.png
vernis animate examples/posters/12_animated_producthunt_card.vrn \
  -o teaser.gif --frames 12 --fps 10 --fx shimmer

# Scaffold any of 6 curated 100/100 starter templates in 1 second
vernis init --list
vernis init --template og -o launch_og.vrn
vernis init --template poster -o swiss_poster.vrn

# Migrate existing Satori / Playwright / Tailwind HTML+CSS directly into .vrn
vernis import-html examples/html/satori_migration_card.html -o card.vrn --size 1200x630
vernis render card.vrn -o card.png

# Print Prepress CMYK ink-limit (TAC <= 300%), 3mm safe-zone & >= 6pt type audit
vernis eval swiss_poster.vrn --print --dpi 300 --bleed-mm 3

# Render data-viz infographics (with W3C Design Tokens), Retina @2x PNG, SVG, or Print PDF 1.7
vernis render examples/posters/10_fintech_infographic_charts.vrn -o report.png
vernis render examples/posters/10_fintech_infographic_charts.vrn --tokens examples/tokens/fintech_brand.json -o report.svg
vernis render examples/posters/01_tech_launch_og.vrn -o og_retina.png --scale 2
vernis render examples/posters/08_swiss_exhibition_3d.vrn -o print_proof.pdf --bleed 36 --crop-marks

# Launch Zero-Dep Live Hot-Reload Browser Studio IDE (live editor, zoom/pan, WCAG badge, Autofix, exports)
vernis studio examples/posters/10_fintech_infographic_charts.vrn --port 4174

# Multi-Size Responsive Kit + Multi-Page Print Campaign PDF Book
vernis kit examples/posters/09_responsive_social_kit.vrn \
  --presets og,twitter,youtube,xhs,ig-story -o out/kit \
  --contact-sheet out/kit_sheet.png --pdf out/campaign_book.pdf --crop-marks --autofix

# 50-poster multi-core batch rendering + contact sheet (1.64s JPG / 1.86s PNG)
vernis batch examples/posters/05_batch_marketing_template.vrn \
  --data examples/posters/campaigns_50.json \
  --out-dir out/batch --format jpg --quality 90 --pattern "{{id}}" \
  --contact-sheet out/contact_sheet.png --cols 5

# Pixel-accurate AI Visual Audit + Autonomous Self-Healing
vernis eval examples/posters/06_autofix_demo.vrn --autofix \
  --render out/fixed.png --before-after out/comparison.png

# Built-in warm 4K / 8K CPU vs GPU kernel microbenchmark
vernis bench
vernis bench --8k
```

---

## Slim 5-Tool MCP Server & Verification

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

See the complete `.vrn` grammar in [`DSL_REFERENCE.md`](DSL_REFERENCE.md). MIT License.
