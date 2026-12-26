# Vernis `.vrn` Pipeline DSL Reference

Vernis scenes are written in `.vrn` — a clean, CSS/Figma-inspired declarative layer & pipeline language designed to be effortless for both humans and LLMs to author and iterate on.

---

## 1. Document Structure

```vrn
// Line comments and /* block comments */ are supported

// 1. Top-level variables & template parameters (with defaults)
$accent = {{accent | "#38BDF8"}};
$title  = {{title | "Vernis Engine"}};

// 2. Reusable style mixins
@style glass_pill {
  radius: 999;
  padding: 8 18;
  fill: rgba(255,255,255,0.10);
  stroke: 1 inside rgba(255,255,255,0.28);
  backdrop-blur: 18 saturate(1.3);
}

// 3. Root canvas block (WxH)
canvas 1200x630 {
  bg: #070913;
  display: flex-col;
  padding: 48;

  // Optional canvas-level post-processing pipeline stage
  |> grade {
    lut: "kodak-portra" 0.4;
    vignette: 0.30 0.60 0.45 #03050C;
    grain: 0.025 1.0 mono;
  }

  // Child layers
  frame#badge use(glass_pill) {
    text#label $title { font: "display" 20 700; fill: #FFFFFF; }
  }
}
```

---

## 2. Variables, Template Parameters & Color Helpers

| Syntax | Description |
| :--- | :--- |
| `{{key}}` | Injects parameter passed via `--param key=val` or batch dataset column |
| `{{key \| default}}` | Injects parameter with fallback default (automatically preserves quotes if default is quoted) |
| `$name = value;` | Defines reusable variable expanded across properties and inline text/image/path shorthands |
| `alpha($c, 0.4)` | Returns color `$c` with alpha set to `0.4` |
| `lighten($c, 0.2)` | Lightens color `$c` in perceptual color space |
| `darken($c, 0.25)` | Darkens color `$c` in perceptual color space |
| `@style name { ... }` | Defines a reusable property bundle applied via `use(name)` or `use(a, b)` on any layer |

---

## 3. Layer Node Types

All nodes accept an optional `#id` identifier (used in `vernis inspect scene` and `vernis eval` audit reports) and optional `use(...)` style mixins:

| Node | Inline Shorthand | Description |
| :--- | :--- | :--- |
| `canvas WxH { ... }` | — | Root scene container (`bg:` / `fill:`, Flexbox/Grid/Block layout, `\|> grade`) |
| `frame#id { ... }` | — | Layout container with fills, strokes, squircle radius, backdrop-blur, shadows, clipping |
| `rect#id { ... }` | — | Rectangle / rounded rectangle / Apple squircle |
| `circle#id { ... }` | — | Circle primitive |
| `ellipse#id { ... }` | — | Ellipse primitive |
| `star#id { ... }` | — | N-pointed star (`points: 5; inner-radius: 0.45;`) |
| `path#id "M..." { ... }` | SVG path `d` string | Full W3C SVG vector path (`M/L/H/V/C/S/Q/T/A/Z`, `fill-rule: nonzero\|evenodd`) |
| `text#id "Hello" { ... }` | Text content / `$var` | Multi-line CJK + Latin typography with wrapping, kerning, gradients, strokes, shadows |
| `image#id "photo.jpg" { ... }` | Image path / `$var` | Embedded PNG/JPEG/WebP image (`fit: cover\|contain\|fill`, `focal: 0.5 0.35`, `role: "subject"`) |

---

## 4. Layout Properties (Flexbox, Grid & Anchor)

| Property | Values / Example |
| :--- | :--- |
| `display` | `flex-row` (`row`/`hstack`), `flex-col` (`col`/`vstack`), `grid`, `block` (`stack`) |
| `position` (`pos`) | `relative` (`flow`), `absolute` (`abs`) |
| `anchor` | `top-left`, `top-center`, `top-right`, `center-left`, `center`, `center-right`, `bottom-left`, `bottom-center`, `bottom-right` (plus short aliases `tl`, `tc`, `tr`, `cl`, `c`, `cr`, `bl`, `bc`, `br`) |
| `x`, `y` | Pixel offset relative to anchor (`x: 40; y: -20;`) |
| `w`, `h`, `size` | `auto`, `420` (px), `50%`, `size: 80 80;` |
| `min-w`, `max-w`, `min-h`, `max-h` | Explicit pixel bounds |
| `padding` (`p`), `margin` (`m`) | 1, 2, or 4 values CSS-style (`padding: 24 32;`) |
| `gap` | Single value or `row col` gap (`gap: 16;` or `gap: 16 24;`) |
| `justify` | `start`, `center`, `end`, `space-between`, `space-around`, `space-evenly` |
| `align`, `align-self` | `start`, `center`, `end`, `stretch` |
| `grow`, `shrink`, `wrap` | Flex growth/shrink factors (`grow: 1;`), wrapping (`wrap: true;`) |
| `cols`, `rows` | CSS Grid tracks: `px`, `%`, `fr`, `auto`, `repeat(3, 1fr)` |
| `col-span`, `row-span` | Grid item span counts (`col-span: 2;`) |
| `z` / `z-index` | Explicit stacking order within parent |

---

## 5. Paint, Fills, Strokes & Visual Effects

### Paints (`fill:` / `bg:`)
Multiple `fill:` declarations stack bottom-to-top on containers/shapes.

| Paint Type | Syntax Example |
| :--- | :--- |
| Solid Color | `#38BDF8`, `#0B0F1A`, `rgba(255,255,255,0.12)`, `hsl(210, 90%, 56%)`, `oklch(0.72 0.16 230)` |
| Linear Gradient | `linear(135deg, #0EA5E9 0%, #8B5CF6 55%, #EC4899 100%)` |
| Radial Gradient | `radial(0.5 0.35, 0.85, rgba(56,189,248,0.45) 0%, rgba(56,189,248,0) 100%)` |
| Conic Gradient | `conic(0.5 0.5, 0deg, #1E1E24 0%, #3F3F4E 25%, #18181E 50%, #3F3F4E 75%, #1E1E24 100%)` |
| Aurora Mesh | `mesh(#060812, (0.2 0.3 0.55 rgba(56,189,248,0.4)), (0.8 0.7 0.55 rgba(139,92,246,0.38)))` |
| Dot Grid | `dot-grid(24, 1.5, rgba(255,255,255,0.10))` |
| Line Grid | `line-grid(48, 1.0, rgba(255,255,255,0.06))` |

### Shape, Stroke, Shadows & Masks

| Property | Syntax Example |
| :--- | :--- |
| `radius` (`r`) | `24` (uniform), `24 0` (TL/BR, TR/BL), `24 24 0 0` (TL TR BR BL) |
| `smooth` | `0.6` (Apple iOS / Figma continuous squircle smoothing in `0.0..=1.0`) |
| `stroke` | `1.5 inside linear(145deg, rgba(255,255,255,0.5), rgba(255,255,255,0.05))` · supports `inside\|center\|outside`, `cap(round\|butt\|square)`, `join(round\|miter\|bevel)`, `dash(8 6)` |
| `backdrop-blur` (`glass`) | `28 saturate(1.45) brightness(1.04) noise(0.02)` |
| `blur` | Gaussian layer blur radius in px (`blur: 48;`) |
| `shadow` | `0 24 56 -8 rgba(0,0,0,0.45)` (multiple allowed; prefix `inset` for inner shadow) |
| `opacity` | `0.0..=1.0` |
| `clip` | `true` (clips children to parent rounded/squircle/path contour while preserving nested backdrop blur) |
| `mask` | `true` (alpha mask), `luminance`, `invert` |
| Transforms | `rotate: -6;`, `scale: 1.05;`, `skew: -8 0;`, `translate: 12 -6;`, `pivot: 0.5 0.5;` |

---

## 6. All 24 Blend Modes (`blend:` or `|> blend`)

- **Standard & Photoshop Separable (13):** `normal`, `multiply`, `screen`, `overlay`, `darken`, `lighten`, `color-dodge`, `color-burn`, `hard-light`, `soft-light`, `difference`, `exclusion`, `add` (`plus-lighter` / `linear-dodge`)
- **Photoshop Non-Separable HSL (4):** `hue`, `saturation`, `color`, `luminosity`
- **Porter-Duff Compositing (7):** `source-in`, `source-out`, `source-atop`, `destination-over`, `destination-in`, `destination-out`, `xor`

---

## 7. Typography Properties (`text` layers)

| Property | Example / Notes |
| :--- | :--- |
| `font` | Shorthand: `font: "display" 64 800;` or `font: "didot" 56 400 italic;` |
| Semantic Families | `"display"`, `"sans"`, `"serif"`, `"didot"`, `"condensed"`, `"mono"`, `"pingfang"`, `"songti"` (or any installed system font family name) |
| `cjk-font` | Explicit CJK fallback family override (e.g. `"Songti SC"` or `"PingFang SC"`) |
| `font-size` (`fs`), `weight`, `italic` | Explicit overrides (`weight: 700;` drives OpenType Variable Font `wght` axis) |
| `tracking` (`letter-spacing`) | Tracking in px (`tracking: -1.6;` for tight headlines, `tracking: 3.5;` for small caps) |
| `leading` (`line-height`) | Line height multiplier (`leading: 1.15;`) |
| `text-align` | `left`, `center`, `right` |
| `max-lines`, `ellipsis`, `uppercase` | Truncation & case control (`max-lines: 2; ellipsis: true;`) |
| `fill` / `bg` | `fill:` styles the glyph ink (supports gradients!); `bg:` fills the text bounding box behind the glyphs |
| `text-stroke` | `2 #000000` (outlined typography) |
| `shadow` | Multi-layer soft text shadows (`shadow: 0 4 16 rgba(0,0,0,0.45);`) |

---

## 8. Pipeline Stages (`|> grade`, `|> blur`, `|> blend`)

Any layer or the root `canvas` can append non-destructive post-processing stages:

```vrn
|> grade {
  exposure: 0.08;                       // EV stops (-2.0..+2.0)
  brightness: 0.02;                     // Additive lift (-1.0..+1.0)
  contrast: 0.10;                       // S-curve contrast (-1.0..+1.0)
  levels: 0.02 1.05 0.98 0.0 1.0;       // in_black gamma in_white out_black out_white
  saturation: 1.12;                     // Saturation multiplier
  vibrance: 0.15;                       // Smart skin-preserving saturation
  temperature: 0.06;                    // Warm (+) / Cool (-)
  tint: -0.02;                          // Magenta (+) / Green (-)
  hue: 12;                              // Hue rotation in degrees
  duotone: #0B1020 #38BDF8;             // Shadow/highlight gradient map
  lut: "kodak-portra" 0.45;             // Built-in preset OR path to any .cube 3D LUT + strength
  vignette: 0.35 0.58 0.45 #03050C;     // strength radius softness color
  grain: 0.03 1.0 mono 42;              // amount size [mono|color] [seed]
}
```

**Built-in Curated 3D LUT Presets:**
- `"kodak-portra"` — Warm editorial skin tones & soft pastel highlight roll-off
- `"cinestill-800t"` — Tungsten cyan shadows with neon halation warmth
- `"teal-orange"` — Classic cinema blockbuster split-toning
- `"fuji-velvia"` — Vivid landscape & product micro-contrast
- `"editorial-matte"` — Lifted velvet blacks for luxury fashion/magazine spreads
- `"noir-silver"` — High-contrast silver-gelatin monochrome

---

## 9. Visual Audit & Autofix Annotations (`role:`)

Tagging layers with semantic `role:` metadata unlocks domain-aware visual checks in `vernis eval --autofix`:
- `role: "subject"` — Marks a hero product or portrait region as protected; `eval` flags any text overlapping >15% of the subject box, and `--autofix` relocates colliding text cleanly outside the focal zone.
- `role: "background"` / `role: "decoration"` — Excluded from foreground collision checks.
- Even without explicit `role: "subject"`, Vernis automatically scans rendered pixels using YCbCr skin-tone cluster detection to identify portrait face regions and protect them from text occlusion.
