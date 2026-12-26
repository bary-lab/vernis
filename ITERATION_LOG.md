# Vernis Iteration Log

Tracks every local release (`v0.1.0` onward), engineering milestones, binary size tracking (`release-lite <= 1.8 MB`, `release-full <= 4.5 MB`), test/clippy verification, and visual design critique passes.

---

## v0.1.0 — Core Architecture, Competitor Analysis & Pixel Foundation
- Completed deep competitor research (`COMPETITOR_ANALYSIS.md`) across ImageMagick, GraphicsMagick, GIMP CLI, libvips/Sharp, Cairo/Skia, Satori, Takumi, Headless Chromium, Figma Headless, and Rust 2D crates.
- Selected unique product name **Vernis** and initialized local Git repository.
- Built core linear/sRGB color engine (`src/color.rs`), premultiplied RGBA8/RGBAf32 pixel buffer (`src/canvas.rs`), zero-bloat PNG encoder/decoder (`src/codec/png.rs`) on `miniz_oxide`, and zero-dep CLI skeleton (`src/main.rs`).
- Verified zero-warning build, tests (5/5 passed), clippy (`-D warnings`), and measured initial `release-lite` binary footprint: **328 KB (336,352 bytes)**.
