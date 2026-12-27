# Vernis 3.9 `.vrn` Pipeline DSL Reference

Vernis scenes are authored in `.vrn` — a clean, CSS/Figma-inspired declarative layer & pipeline language designed for both designers and AI agents.

---

## 1. Document Structure

```vrn
$accent = {{accent | "#38BDF8"}};

@style liquid_glass {
  radius: 28; smooth: 0.65;
  fill: linear(145deg, rgba(255,255,255,0.16), rgba(10,14,28,0.52));
  stroke: 1.5 inside linear(135deg, rgba(255,255,255,0.72), rgba(56,189,248,0.48));
  backdrop-blur: 24 saturate(1.62) brightness(1.06) refract(14) noise(0.015);
}

canvas 1200x630 {
  bg: silk-waves(#04060E, #16103C, #0284C7, #EC4899, 1.15, 22deg);
  |> grade {
    lut: "kodak-portra" 0.35;
    bloom: 0.72 20 0.24 #BAE6FD;
    chromatic: 0.75;
    vignette: 0.40 0.66 0.48 #020308;
    grain: 0.018 1.0 mono;
  }

  sculpture#knot "torus-knot" {
    position: absolute; x: 640; y: -40; w: 520; h: 520;
    material: "glass"; primary: #38BDF8; secondary: #8B5CF6; accent: #F472B6;
    yaw: 26; pitch: 26; zoom: 1.08;
  }

  frame#hero use(liquid_glass) {
    position: absolute; x: 680; y: 274; w: 460; h: 300;
    rotate-x: 3.5; rotate-y: -7.5; perspective: 1350; sheen: 0.34;
    padding: 24; display: flex-col; justify: space-between;
    text#title "Vernis [#38BDF8 bold 3.9]" { rich: true; font: "display" 44 800; fill: #FFFFFF; }
    barcode#build "VRN-3.9-PURE-RUST" { w: 220; h: 36; color: #FFFFFF; }
  }
}
```

---

## 2. Variables, Template Injection & Mixins

| Syntax | Description |
| :--- | :--- |
| `{{key}}` / `{{key \| default}}` | Injects `--param key=val` or CSV/JSON/JSONL batch column (preserves quotes when default is quoted) |
| `$name = value;` | Declares reusable variable expanded across properties and inline shorthands |
| `alpha(c, a)` / `lighten(c, f)` / `darken(c, f)` | Color helper expressions |
| `@style name { ... }` + `use(a, b)` | Reusable style mixins composed onto any layer |

---

## 3. Layer Node Types

| Node | Shorthand | Description |
| :--- | :--- | :--- |
| `canvas WxH { ... }` | — | Root scene container (`bg:`, layout, `\|> grade`) |
| `frame#id` / `rect#id` | — | Auto-layout container / rounded rect / Apple squircle |
| `circle#id` / `ellipse#id` / `star#id` | — | Vector geometric primitives (`star`: `points`, `inner-ratio`) |
| `path#id "M..."` | SVG `d` | Full W3C SVG vector path (`viewbox: x y w h;`, `fill-rule: nonzero\|evenodd;`) |
| `text#id "Hello"` | Text / `$var` | CJK + Latin typography with rich inline spans & circular curved arcs |
| `image#id "photo.jpg"` | Path / `$var` | Embedded PNG/JPEG/WebP (`fit: cover\|contain\|fill`, `focal: 0.5 0.35`) |
| `qr#id "https://..."` | Payload / `$var` | Pure-Rust scannable ISO/IEC 18004 Level-M vector QR code (`dot-radius: 0.28;`, `fill:`, `bg:`, `padding:`) |
| `barcode#id "SKU-042"` | ASCII payload / `$var` | Pure-Rust ISO/IEC 15417 **Code-128B** analytical vector barcode (`color:`, `bg:`, `padding:`, SVG export) |
| `svg#id "<svg ...>...</svg>"` | Inline SVG or `.svg` path | Multi-shape SVG vector icon importer (`<path>`, `<circle>`, `<ellipse>`, `<rect>`, `<line>`, `<polygon>`, `<polyline>`, `currentColor`) |
| `sculpture#id "torus-knot"` | Sculpture kind | **Physically-Based Multi-Core 3D Raymarched Studio Sculpture**: `torus-knot`, `headphones`, `chrome-orb`, `prism-arch`, `crystal-rings`, `liquid-ribbon`; materials: `glass`, `titanium`, `chrome`, `obsidian-gold`, `ceramic`; props: `primary`, `secondary`, `accent`, `yaw`, `pitch`, `zoom`, `roughness`, plus `scale: 1 -1;` for glossy floor mirror reflections! |

---

## 4. Layout & 2D/3D Transforms

- **Layout:** `display` (`flex-row`, `flex-col`, `grid`, `block`), `position` (`relative`, `absolute`), `anchor` (`top-left`..`bottom-right` or `tl`..`br`), `x`, `y`, `w`, `h`, `size`, `min-w`/`max-w`/`min-h`/`max-h`, `padding`, `margin`, `gap`, `justify`, `align`, `align-self`, `grow`, `shrink`, `wrap`, `cols`/`rows` (`px`, `%`, `fr`, `auto`, `repeat(n, track)`), `col-span`, `row-span`, `z-index`.
- **2D & 3D Transforms:**
  - `rotate` (`rotate-z`), `scale` (supports `scale: 1 -1;` lossless local flip on 3D sculptures for floor reflections), `skew`, `translate`, `pivot: 0.5 0.5;`
  - **`rotate-x: 9;`** / **`rotate-y: -15;`** / **`perspective: 1150;`** — True 3×3 planar projective 3D perspective warping of entire containers + exact 3D-projected `backdrop-blur` silhouettes!
  - **`sheen: 0.42;`** — Realistic optical diagonal studio glass specular sheen across 3D-tilted surfaces.

---

## 5. Paints, Generative Studio Shaders, Liquid Glass & Blend Modes

### Paints (`fill:` / `bg:`) — Stackable bottom-to-top
- Solid: `#38BDF8`, `rgba(255,255,255,0.12)`, `hsl(...)`, `oklch(...)`
- Gradients (with Jimenez IGN anti-banding dithering):
  - `linear(135deg, #0EA5E9 0%, #8B5CF6 100%)`
  - `radial(0.5 0.4 0.7 0.7, rgba(56,189,248,0.45) 0%, rgba(56,189,248,0) 100%)`
  - `conic(0.5 0.5 22, #18181E 0%, #3F3F4E 50%, #18181E 100%)`
  - `mesh(#050712, (0.2 0.25 0.55 rgba(56,189,248,0.4)), (0.8 0.7 0.55 rgba(139,92,246,0.38)))`
- **Generative Studio Shaders (v3.4+):**
  - **`silk-waves(base, c1, c2, c3, [scale], [angle])`** — 2-level Inigo Quilez domain-warped fBm flowing liquid-silk ribbons
  - **`topography(bg, line_color, [scale], [levels], [width])`** — Gradient-normalized anti-aliased Swiss elevation contour maps
  - **`caustics(base, glow, [scale], [intensity])`** — Intersecting Voronoi refracted liquid-glass light filaments
  - **`ray-burst(cx, cy, color, [rays], [twist], [softness])`** — Seamless C∞ volumetric studio god-rays with incandescent core
  - **`bokeh(c1, c2, [count], [min_r], [max_r], [seed])`** — Fast-prime f/1.4 optical bokeh orbs with Fresnel rims & soft DoF falloff
- Procedural Studio Textures:
  - `dot-grid(rgba(255,255,255,0.08) 28 1.0)`
  - `line-grid(rgba(18,20,26,0.05) 80 1.0)`
  - **`brushed-metal(base, streak, angle_deg, contrast)`** — Anisotropic brushed titanium/aluminum streaks
  - **`halftone(bg, dot, spacing, angle_deg, ratio)`** — Rotated Swiss/risograph dot screen
  - **`paper-grain(base, intensity)`** — Multi-octave fine-art cotton rag paper texture
  - **`scanlines(color, spacing, thickness)`** — Subtle horizontal scanlines

### Apple Liquid Glass, Shapes, Shadows & 24 Blend Modes
- `radius`, `smooth` (`0.6`–`0.65` = Apple/Figma continuous squircle)
- `stroke` (`width inside|center|outside paint cap(...) join(...) dash(...)`)
- **`backdrop-blur: 24 saturate(1.6) brightness(1.06) refract(14) noise(0.015);`**
  - Adding **`refract(N)`** activates **Apple Liquid Glass optical bevel refraction**: 2-pass Chamfer Euclidean bevel distance field, curved rim magnification blending crisp & frosted patches, prismatic RGB chromatic dispersion, and directional Fresnel specular rim glints!
- `blur`, `shadow` (multiple, prefix `inset`), `clip: true;`, `mask: true|luminance|invert;`
- **24 Blend Modes (`blend:`):** `normal`, `multiply`, `screen`, `overlay`, `darken`, `lighten`, `color-dodge`, `color-burn`, `hard-light`, `soft-light`, `difference`, `exclusion`, `add` (`plus-lighter`), `hue`, `saturation`, `color`, `luminosity`, `source-in`, `source-out`, `source-atop`, `destination-over`, `destination-in`, `destination-out`, `xor`.

---

## 6. Typography, Rich Inline Spans & Curved Arc Text

- `font: "display|sans|serif|didot|condensed|mono|pingfang|songti" size weight [italic];`, `cjk-font`, `tracking`, `leading`, `text-align`, `max-lines`, `ellipsis`, `uppercase`, `text-stroke`, `text-shadow`
- **Rich Inline Spans (`rich: true;`):**
  - `**bold text**`
  - `[#38BDF8 colored text]`
  - `[0.62x #DFC08E ¥] [bold 3,899]` (combine hex color, weight keyword/number, and relative scale `0.2x..4.0x`)
- **Vector Circular / Arc Curved Typography:**
  - `arc-radius: 88;` — Radius in px
  - `arc-angle: -90;` — Center angle in degrees (`-90` = top 12 o'clock, `90` = bottom 6 o'clock)
  - `arc-inside: true;` — Curves text right-side-up left-to-right along bottom inner arc (vinyl center labels, luxury seals)

---

## 7. Cinema Color Grading & Optical FX (`|> grade { ... }`)

```vrn
|> grade {
  exposure: 0.08;
  brightness: 0.02;
  contrast: 0.08;
  levels: 0.02 1.05 0.98 0.0 1.0;
  saturation: 1.12;
  vibrance: 0.14;
  temperature: 0.05;
  tint: -0.02;
  hue: 10;
  shadows: #1E3A8A 0.25;                // 3-way shadow lift color wheel
  highlights: #FEF3C7 0.25;             // 3-way highlight gain color wheel
  duotone: #0B1020 #38BDF8;
  lut: "kodak-portra" 0.45;             // Preset or .cube file + intensity
  bloom: 0.72 22 0.28 #FF6E4A;          // threshold radius intensity [tint]
  chromatic: 1.2;                       // Radial RGB chromatic aberration (px at corner)
  sharpen: 0.22 1.0;                    // Unsharp mask amount radius
  vignette: 0.35 0.60 0.45 #03050C;
  grain: 0.025 1.0 mono;
}
```

**Built-in 3D LUT Presets:** `kodak-portra`, `cinestill-800t`, `teal-orange`, `fuji-velvia`, `editorial-matte`, `noir-silver`.
