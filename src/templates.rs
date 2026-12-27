//! Built-in curated commercial starter templates for `vernis init`.
//! Every template is 100% self-contained (zero external file dependencies)
//! and verified against `vernis eval` across macOS, Linux, and Windows.

#[derive(Debug, Clone, Copy)]
pub struct StarterTemplate {
    pub id: &'static str,
    pub title: &'static str,
    pub dimensions: &'static str,
    pub description: &'static str,
    pub source: &'static str,
}

pub const TEMPLATES: &[StarterTemplate] = &[
    StarterTemplate {
        id: "og",
        title: "Open Graph Tech Launch Card",
        dimensions: "1200x630",
        description: "Social launch hero with Silk Waves, Liquid Glass, 3D PBR Torus Knot & Code-128",
        source: TEMPLATE_OG,
    },
    StarterTemplate {
        id: "product",
        title: "Luxury Commercial Product Ad",
        dimensions: "1200x1600",
        description: "Studio product poster with 3D PBR Titanium Headphones, mirror reflection, QR & barcode",
        source: TEMPLATE_PRODUCT,
    },
    StarterTemplate {
        id: "appstore",
        title: "App Store Flagship Screenshot",
        dimensions: "1242x2208",
        description: "Brushed-titanium phone showcase with live 3D Crystal Rings canvas & feature cards",
        source: TEMPLATE_APPSTORE,
    },
    StarterTemplate {
        id: "infographic",
        title: "Annual Data-Viz Infographic",
        dimensions: "1200x1600",
        description: "Executive bento report featuring native sparkline, bar, donut & KPI ring charts",
        source: TEMPLATE_INFOGRAPHIC,
    },
    StarterTemplate {
        id: "poster",
        title: "Swiss Exhibition Print Poster",
        dimensions: "1200x1600",
        description: "Print-safe Swiss editorial poster (300-DPI ready, safe margins, CMYK-safe ink) & 3D Prism Arch",
        source: TEMPLATE_POSTER,
    },
    StarterTemplate {
        id: "kit",
        title: "Multi-Platform Responsive Social Kit",
        dimensions: "1200x630 (responsive)",
        description: "Parameterized Flexbox/Grid template for `vernis kit --presets og,twitter,ig-story,xhs,youtube`",
        source: TEMPLATE_KIT,
    },
];

pub fn list_templates() -> &'static [StarterTemplate] {
    TEMPLATES
}

pub fn get_template(name: &str) -> Option<&'static StarterTemplate> {
    let lower = name.trim().to_ascii_lowercase();
    let key = match lower.as_str() {
        "og" | "launch" | "social-og" => "og",
        "product" | "ecommerce" | "ad" => "product",
        "appstore" | "app" | "mockup" => "appstore",
        "infographic" | "charts" | "report" => "infographic",
        "poster" | "swiss" | "print" | "exhibition" => "poster",
        "kit" | "social" | "responsive" => "kit",
        other => other,
    };
    TEMPLATES.iter().find(|t| t.id == key)
}

const TEMPLATE_OG: &str = r##"// Vernis Starter Template: Open Graph Tech Launch Card (1200x630)
// Render: vernis render poster.vrn -o og.png

canvas 1200x630 {
  bg: silk-waves(#050814, #171242, #0284C7, #EC4899, 1.15, 24deg);
  display: flex-col;
  justify: space-between;
  padding: 44 52;

  |> grade {
    contrast: 0.06;
    bloom: 0.74 18 0.22 #BAE6FD;
    vignette: 0.38 0.66 0.48 #02040A;
    grain: 0.016 1.0 mono;
  }

  frame#bg_scrim {
    position: absolute; x: 0; y: 0; w: 1200; h: 630;
    fill: linear(135deg, rgba(5,8,20,0.84) 0%, rgba(5,8,20,0.62) 55%, rgba(5,8,20,0.44) 100%);
    role: "decor";
  }
  frame#bg_dots {
    position: absolute; x: 0; y: 0; w: 1200; h: 630;
    fill: dot-grid(rgba(255,255,255,0.06) 28 1.0);
    role: "decor";
  }

  frame#top_bar {
    w: 100%; display: flex-row; justify: space-between; align: center;

    frame#brand_pill {
      radius: 999; padding: 7 16;
      fill: rgba(8,12,24,0.78);
      stroke: 1 inside rgba(56,189,248,0.58);
      backdrop-blur: 14 saturate(1.4) refract(6);
      text#brand_txt "VERNIS STUDIO  ·  RELEASE 4.3" {
        font: "mono" 12.5 700; tracking: 1.4; fill: #F0F9FF;
      }
    }

    frame#live_pill {
      radius: 999; padding: 7 15;
      fill: rgba(16,185,129,0.22);
      stroke: 1 inside rgba(52,211,153,0.56);
      text#live_txt "PURE RUST · 1.2 MiB" {
        font: "mono" 12 700; tracking: 1.1; fill: #A7F3D0;
      }
    }
  }

  frame#hero_row {
    w: 100%; grow: 1;
    display: flex-row; justify: space-between; align: center; gap: 36;

    frame#copy_col {
      grow: 1; align-self: stretch;
      display: flex-col; justify: center; align: start; gap: 14;

      text#eyebrow "HEADLESS VISUAL COMPOSITING ENGINE" {
        shrink: 0; font: "mono" 13 700; tracking: 1.8; fill: #7DD3FC;
      }
      text#headline "DESIGN AT\nNATIVE SPEED." {
        shrink: 0; font: "display" 62 800; tracking: -2.0; leading: 1.02;
        fill: linear(100deg, #FFFFFF 0%, #E0F2FE 56%, #7DD3FC 100%);
        text-shadow: 0 10 30 rgba(56,189,248,0.30);
        role: "headline";
      }
      text#sub "Declarative Flexbox, CSS Grid, 3D PBR sculptures, native vector charts & print-ready PDF 1.7 in a single zero-dep binary." {
        shrink: 0; font: "sans" 18 400; leading: 1.46; fill: #CBD5E1;
      }
    }

    frame#stage_card {
      shrink: 0; w: 320; h: 320; radius: 28; smooth: 0.65;
      fill: linear(145deg, rgba(255,255,255,0.12) 0%, rgba(10,14,28,0.62) 60%, rgba(8,12,24,0.80) 100%);
      stroke: 1.4 inside linear(135deg, rgba(255,255,255,0.62), rgba(255,255,255,0.10) 52%, rgba(56,189,248,0.52));
      backdrop-blur: 20 saturate(1.5) refract(12);
      shadow: 0 28 60 rgba(0,0,0,0.62);
      clip: true; role: "product";

      sculpture#orb "torus-knot" {
        position: absolute; anchor: center; w: 94%; h: 94%;
        material: "glass"; primary: #38BDF8; secondary: #8B5CF6; accent: #F472B6;
        yaw: 24; pitch: 24; zoom: 1.12; roughness: 0.12;
      }
    }
  }

  frame#footer {
    w: 100%; radius: 16; padding: 11 20;
    fill: rgba(8,12,24,0.78); stroke: 1 inside rgba(255,255,255,0.20);
    display: flex-row; justify: space-between; align: center;

    frame#stats {
      display: flex-row; align: center; gap: 24;
      text#s1 "305× Faster Cold Start" { font: "mono" 13 700; fill: #FFFFFF; }
      text#s2 "100/100 WCAG Eval" { font: "mono" 13 600; fill: #7DD3FC; }
      text#s3 "PNG · SVG · WebP · PDF" { font: "mono" 13 600; fill: #A7F3D0; }
    }
    barcode#bc "VRN-4.3-OG" { w: 152; h: 24; color: #F1F5F9; }
  }
}
"##;

const TEMPLATE_PRODUCT: &str = r##"// Vernis Starter Template: Luxury Commercial Product Ad (1200x1600)
// Render: vernis render product.vrn -o product.png

canvas 1200x1600 {
  bg: linear(180deg, #060913 0%, #0E152B 52%, #05070F 100%);

  |> grade {
    contrast: 0.06;
    bloom: 0.76 18 0.20 #E2E8F0;
    vignette: 0.42 0.64 0.50 #020308;
    grain: 0.016 1.0 mono;
  }

  frame#bg_rays {
    position: absolute; x: 0; y: 0; w: 1200; h: 960;
    fill: ray-burst(0.5, 0.24, rgba(148,163,184,0.34), 10, 0.08, 0.65);
    blend: screen; role: "decor";
  }
  frame#bg_dots {
    position: absolute; x: 0; y: 0; w: 1200; h: 1600;
    fill: dot-grid(rgba(255,255,255,0.05) 30 1.0);
    role: "decor";
  }

  frame#header {
    position: absolute; x: 64; y: 58; w: 1072;
    display: flex-row; justify: space-between; align: center;

    frame#brand_tag {
      radius: 999; padding: 8 18;
      fill: rgba(15,23,42,0.82); stroke: 1 inside rgba(226,232,240,0.34);
      text#bt "AURA ACOUSTICS  ·  STUDIO SERIES" {
        font: "mono" 12.5 700; tracking: 1.8; fill: #F8FAFC;
      }
    }
    text#edition "FLAGSHIP EDITION · 2026" {
      font: "mono" 12.5 700; tracking: 1.6; fill: #94A3B8;
    }
  }

  frame#title_block {
    position: absolute; x: 64; y: 132; w: 1072;
    display: flex-col; align: center; gap: 12;

    text#title "TITANIUM ONE" {
      font: "display" 82 800; tracking: -2.4; text-align: center;
      fill: linear(180deg, #FFFFFF 0%, #CBD5E1 64%, #94A3B8 100%);
      role: "headline";
    }
    text#subtitle "Grade-5 milled acoustic architecture with lossless spatial studio monitoring." {
      font: "sans" 21 400; text-align: center; fill: #CBD5E1;
    }
  }

  // Glossy Studio Pedestal & 3D PBR Headphones + Mirror Reflection
  circle#stage_glow {
    position: absolute; x: 240; y: 340; w: 720; h: 720;
    fill: radial(0.5 0.5 0.5 0.5, rgba(56,189,248,0.28) 0%, rgba(148,163,184,0.12) 55%, rgba(0,0,0,0) 100%);
    blend: screen; blur: 36; role: "decor";
  }
  sculpture#product_refl "headphones" {
    position: absolute; x: 260; y: 785; w: 680; h: 420;
    material: "titanium"; primary: #E2E8F0; secondary: #38BDF8; accent: #F59E0B;
    yaw: -18; pitch: 12; zoom: 1.06; roughness: 0.22;
    scale: 1 -1; opacity: 0.20; blur: 4; role: "decor";
  }
  sculpture#product_hero "headphones" {
    position: absolute; x: 260; y: 340; w: 680; h: 680;
    material: "titanium"; primary: #F1F5F9; secondary: #38BDF8; accent: #F59E0B;
    yaw: -18; pitch: 12; zoom: 1.06; roughness: 0.16;
    shadow: 0 36 72 rgba(0,0,0,0.72);
    role: "product";
  }

  frame#specs_grid {
    position: absolute; x: 64; y: 1096; w: 1072; h: 204;
    display: grid; cols: 1fr 1fr 1fr; gap: 20;

    frame#sp1 {
      radius: 22; padding: 24;
      fill: rgba(12,18,34,0.82); stroke: 1.2 inside rgba(255,255,255,0.20);
      backdrop-blur: 18 saturate(1.4) refract(10);
      display: flex-col; justify: space-between;
      text#sp1_k "DRIVER ARCHITECTURE" { font: "mono" 12 700; tracking: 1.5; fill: #7DD3FC; }
      text#sp1_v "50 mm Beryllium" { font: "display" 30 800; fill: #FFFFFF; }
      text#sp1_s "5 Hz – 48 kHz studio curve" { font: "sans" 15 400; fill: #CBD5E1; }
    }
    frame#sp2 {
      radius: 22; padding: 24;
      fill: rgba(12,18,34,0.82); stroke: 1.2 inside rgba(255,255,255,0.20);
      backdrop-blur: 18 saturate(1.4) refract(10);
      display: flex-col; justify: space-between;
      text#sp2_k "ACTIVE ISOLATION" { font: "mono" 12 700; tracking: 1.5; fill: #FDE68A; }
      text#sp2_v "-46 dB Hybrid" { font: "display" 30 800; fill: #FFFFFF; }
      text#sp2_s "8-mic adaptive acoustic array" { font: "sans" 15 400; fill: #CBD5E1; }
    }
    frame#sp3 {
      radius: 22; padding: 24;
      fill: rgba(12,18,34,0.82); stroke: 1.2 inside rgba(255,255,255,0.20);
      backdrop-blur: 18 saturate(1.4) refract(10);
      display: flex-col; justify: space-between;
      text#sp3_k "ENDURANCE" { font: "mono" 12 700; tracking: 1.5; fill: #A7F3D0; }
      text#sp3_v "64 Hours" { font: "display" 30 800; fill: #FFFFFF; }
      text#sp3_s "USB-C lossless + rapid charge" { font: "sans" 15 400; fill: #CBD5E1; }
    }
  }

  frame#footer {
    position: absolute; x: 64; y: 1344; w: 1072; h: 192;
    radius: 24; padding: 24 30;
    fill: rgba(10,14,28,0.86); stroke: 1.2 inside rgba(255,255,255,0.22);
    display: flex-row; justify: space-between; align: center;

    frame#ft_copy {
      display: flex-col; gap: 10;
      text#price "$649  ·  AVAILABLE WORLDWIDE" {
        font: "display" 32 800; fill: #FFFFFF;
      }
      text#cta "Reserve your serialized Grade-5 unit at aura-audio.example" {
        font: "sans" 17 400; fill: #CBD5E1;
      }
      barcode#prod_bc "AURA-TI1-2026" { w: 204; h: 34; color: #E2E8F0; }
    }

    qr#prod_qr "https://aura-audio.example/titanium-one" {
      size: 118 118; padding: 8; radius: 14;
      bg: #FFFFFF; fill: #060913; dot-radius: 0.24;
    }
  }
}
"##;

const TEMPLATE_APPSTORE: &str = r##"// Vernis Starter Template: App Store Flagship Screenshot (1242x2208)
// Render: vernis render appstore.vrn -o appstore.png

canvas 1242x2208 {
  bg: silk-waves(#060A18, #191547, #0284C7, #A855F7, 1.05, 18deg);

  |> grade {
    contrast: 0.05;
    bloom: 0.76 20 0.22 #BAE6FD;
    vignette: 0.36 0.66 0.50 #03050C;
    grain: 0.015 1.0 mono;
  }

  frame#bg_scrim {
    position: absolute; x: 0; y: 0; w: 1242; h: 2208;
    fill: linear(180deg, rgba(6,10,24,0.82) 0%, rgba(6,10,24,0.58) 45%, rgba(6,10,24,0.86) 100%);
    role: "decor";
  }

  frame#hero_copy {
    position: absolute; x: 76; y: 88; w: 1090;
    display: flex-col; align: center; gap: 18;

    frame#badge {
      radius: 999; padding: 9 22;
      fill: rgba(56,189,248,0.20); stroke: 1.2 inside rgba(125,211,252,0.58);
      text#b_txt "DESIGN AWARD FINALIST · PRO WORKFLOW" {
        font: "mono" 15 700; tracking: 1.6; fill: #E0F2FE;
      }
    }
    text#headline "STUDIO LAYERS\nIN YOUR POCKET." {
      font: "display" 82 800; tracking: -2.4; leading: 1.04; text-align: center;
      fill: linear(110deg, #FFFFFF 0%, #E0F2FE 60%, #7DD3FC 100%);
      role: "headline";
    }
    text#sub "Live 3D PBR lighting, Liquid Glass materials & one-tap 300-DPI PDF export." {
      font: "sans" 26 400; leading: 1.38; text-align: center; fill: #CBD5E1;
    }
  }

  // Brushed-Titanium Phone Shell
  frame#phone_chassis {
    position: absolute; x: 171; y: 492; w: 900; h: 1510;
    radius: 86; smooth: 0.68; padding: 24;
    fill: brushed-metal(#CBD5E1, #475569, 90deg, 0.65);
    stroke: 2 inside rgba(255,255,255,0.68);
    shadow: 0 42 96 rgba(0,0,0,0.72);

    frame#phone_screen {
      w: 100%; h: 100%; radius: 66; smooth: 0.68;
      fill: linear(180deg, #070C1D 0%, #0E1730 55%, #070B18 100%);
      clip: true;
      display: flex-col; justify: space-between; padding: 34 36 42 36; gap: 24;

      // Dynamic Island
      frame#island_row {
        w: 100%; display: flex-row; justify: center;
        frame#island { w: 210; h: 42; radius: 999; fill: #02040A; role: "decor"; }
      }

      frame#ui_hdr {
        w: 100%; display: flex-row; justify: space-between; align: center;
        text#ui_t "SCENE · CRYSTAL PRISM" { font: "mono" 16 700; tracking: 1.4; fill: #7DD3FC; }
        frame#ui_pill {
          radius: 999; padding: 7 16;
          fill: rgba(16,185,129,0.22); stroke: 1 inside rgba(52,211,153,0.52);
          text#ui_p "120 FPS METAL" { font: "mono" 14 700; fill: #A7F3D0; }
        }
      }

      frame#viewport_stage {
        w: 100%; h: 680; radius: 34; smooth: 0.65;
        fill: linear(145deg, rgba(255,255,255,0.10) 0%, rgba(8,12,26,0.72) 100%);
        stroke: 1.4 inside rgba(255,255,255,0.26);
        clip: true; role: "product";

        sculpture#ui_sculpt "crystal-rings" {
          position: absolute; anchor: center; w: 92%; h: 92%;
          material: "glass"; primary: #38BDF8; secondary: #8B5CF6; accent: #F472B6;
          yaw: 22; pitch: 20; zoom: 1.14; roughness: 0.12;
        }
      }

      frame#tool_cards {
        w: 100%; display: grid; cols: 1fr 1fr; gap: 18;

        frame#tc1 {
          radius: 22; padding: 20;
          fill: rgba(15,23,42,0.86); stroke: 1 inside rgba(255,255,255,0.20);
          display: flex-col; gap: 8;
          text#tc1_k "OPTICAL REFRACT" { font: "mono" 13 700; tracking: 1.3; fill: #7DD3FC; }
          text#tc1_v "IOR 1.52 Glass" { font: "display" 26 800; fill: #FFFFFF; }
        }
        frame#tc2 {
          radius: 22; padding: 20;
          fill: rgba(15,23,42,0.86); stroke: 1 inside rgba(255,255,255,0.20);
          display: flex-col; gap: 8;
          text#tc2_k "COLOR PIPELINE" { font: "mono" 13 700; tracking: 1.3; fill: #FBCFE8; }
          text#tc2_v "3D Cube LUT" { font: "display" 26 800; fill: #FFFFFF; }
        }
      }

      frame#export_btn {
        w: 100%; radius: 22; padding: 20 26;
        fill: linear(90deg, #0284C7 0%, #6366F1 100%);
        display: flex-row; justify: center; align: center;
        text#eb_t "EXPORT 300-DPI PRINT PDF" {
          font: "display" 22 800; tracking: 0.8; fill: #FFFFFF;
        }
      }
    }
  }

  frame#bottom_caption {
    position: absolute; x: 76; y: 2054; w: 1090;
    display: flex-row; justify: center; align: center; gap: 36;
    text#bc1 "★ 4.9 Rating" { font: "mono" 20 700; fill: #FDE68A; }
    text#bc2 "Zero Cloud Lock-In" { font: "mono" 20 600; fill: #E2E8F0; }
    text#bc3 "100% On-Device" { font: "mono" 20 600; fill: #A7F3D0; }
  }
}
"##;

const TEMPLATE_INFOGRAPHIC: &str = r##"// Vernis Starter Template: Annual Data-Viz Infographic (1200x1600)
// Render: vernis render infographic.vrn -o infographic.png

@style glass_card {
  radius: 24;
  smooth: 0.65;
  padding: 24 28;
  fill: linear(148deg, rgba(255,255,255,0.10) 0%, rgba(10,14,28,0.78) 58%, rgba(6,9,18,0.90) 100%);
  stroke: 1.3 inside rgba(255,255,255,0.24);
  backdrop-blur: 18 saturate(1.45) refract(10);
  shadow: 0 24 56 rgba(0,0,0,0.52);
}

canvas 1200x1600 {
  bg: silk-waves(#050814, #141236, #0284C7, #EC4899, 1.08, 22deg);

  |> grade {
    contrast: 0.05;
    vignette: 0.36 0.66 0.48 #020308;
    grain: 0.015 1.0 mono;
  }

  frame#bg_scrim {
    position: absolute; x: 0; y: 0; w: 1200; h: 1600;
    fill: linear(180deg, rgba(5,8,20,0.84) 0%, rgba(5,8,20,0.72) 50%, rgba(5,8,20,0.88) 100%);
    role: "decor";
  }

  frame#masthead {
    position: absolute; x: 64; y: 64; w: 1072;
    display: flex-col; gap: 12;

    text#kicker "EXECUTIVE TELEMETRY  ·  ANNUAL BENCHMARK" {
      font: "mono" 13 700; tracking: 1.8; fill: #7DD3FC;
    }
    text#title "CLOUD & AI GROWTH REPORT" {
      font: "display" 64 800; tracking: -2.0;
      fill: linear(95deg, #FFFFFF 0%, #E0F2FE 56%, #7DD3FC 100%);
      role: "headline";
    }
    text#sub "Declarative native vector charts exported losslessly to PNG, SVG, WebP & multi-page PDF 1.7." {
      font: "sans" 19 400; fill: #CBD5E1;
    }
  }

  frame#spark_card use(glass_card) {
    position: absolute; x: 64; y: 274; w: 1072; h: 356;
    display: flex-col; justify: space-between;

    frame#sp_top {
      w: 100%; display: flex-row; justify: space-between; align: center;
      frame#sp_l {
        display: flex-col; gap: 4;
        text#sp_k "ANNUALIZED RUN RATE · 12-MONTH TRAJECTORY" { font: "mono" 12 700; tracking: 1.5; fill: #7DD3FC; }
        text#sp_v "$4.82 Billion" { font: "display" 44 800; fill: #FFFFFF; }
      }
      frame#sp_r {
        radius: 999; padding: 8 16;
        fill: rgba(16,185,129,0.22); stroke: 1 inside rgba(52,211,153,0.52);
        text#sp_rt "+318% YoY" { font: "mono" 14 700; fill: #A7F3D0; }
      }
    }

    chart#spark "sparkline" {
      w: 1016; h: 194;
      values: 16 22 28 26 38 45 54 62 71 82 91 100;
      fill: linear(90deg, #38BDF8 0%, #8B5CF6 55%, #F472B6 100%);
      thickness: 3.6; area-opacity: 0.34; grid: rgba(255,255,255,0.08); show-peak: true;
    }
  }

  frame#mid_grid {
    position: absolute; x: 64; y: 658; w: 1072; h: 400;
    display: grid; cols: 1fr 1fr; gap: 24;

    frame#bar_card use(glass_card) {
      display: flex-col; justify: space-between;
      text#bc_t "Quarterly Throughput" { font: "display" 24 800; fill: #FFFFFF; }
      chart#bars "bar" {
        w: 468; h: 278;
        values: 32 46 58 72 86 100;
        labels: "Q1" "Q2" "Q3" "Q4" "Q5" "Q6";
        fill: linear(180deg, #38BDF8 0%, #6366F1 100%);
        grid: rgba(255,255,255,0.09); label-color: #CBD5E1; bar-radius: 9; gap: 0.34;
      }
    }

    frame#donut_card use(glass_card) {
      display: flex-col; justify: space-between; align: center;
      text#dc_t "Resource Allocation" { font: "display" 24 800; fill: #FFFFFF; }
      chart#donut "donut" {
        w: 256; h: 256;
        values: 44 26 18 12;
        colors: #38BDF8 #8B5CF6 #F472B6 #34D399;
        track: rgba(255,255,255,0.09); thickness: 28; gap: 4.5;
        center-label: "$4.8B"; center-sub: "DEPLOYED"; label-color: #FFFFFF;
      }
    }
  }

  frame#rings_grid {
    position: absolute; x: 64; y: 1086; w: 1072; h: 290;
    display: grid; cols: 1fr 1fr 1fr; gap: 24;

    frame#r1 use(glass_card) {
      display: flex-col; justify: space-between; align: center;
      chart#ring1 "ring" {
        w: 162; h: 162; values: 99.4; thickness: 13;
        track: rgba(255,255,255,0.11); fill: linear(135deg, #34D399, #38BDF8);
        center-label: "99.98%"; center-sub: "SLA"; label-color: #FFFFFF;
      }
      text#r1_t "Edge Availability" { font: "display" 18 700; fill: #FFFFFF; }
    }
    frame#r2 use(glass_card) {
      display: flex-col; justify: space-between; align: center;
      chart#ring2 "ring" {
        w: 162; h: 162; values: 84.2; thickness: 13;
        track: rgba(255,255,255,0.11); fill: linear(135deg, #38BDF8, #8B5CF6);
        center-label: "84.2%"; center-sub: "MARGIN"; label-color: #FFFFFF;
      }
      text#r2_t "Gross Margin" { font: "display" 18 700; fill: #FFFFFF; }
    }
    frame#r3 use(glass_card) {
      display: flex-col; justify: space-between; align: center;
      chart#ring3 "ring" {
        w: 162; h: 162; values: 94.6; thickness: 13;
        track: rgba(255,255,255,0.11); fill: linear(135deg, #8B5CF6, #F472B6);
        center-label: "94.6%"; center-sub: "UTIL"; label-color: #FFFFFF;
      }
      text#r3_t "Cluster Utilization" { font: "display" 18 700; fill: #FFFFFF; }
    }
  }

  frame#footer {
    position: absolute; x: 64; y: 1404; w: 1072; h: 132;
    radius: 22; padding: 18 28;
    fill: rgba(8,12,24,0.84); stroke: 1 inside rgba(255,255,255,0.22);
    display: flex-row; justify: space-between; align: center;

    frame#ft_l {
      display: flex-col; gap: 6;
      text#ft_k "VERNIS VECTOR DATA-VIZ ENGINE" { font: "mono" 13 700; tracking: 1.5; fill: #7DD3FC; }
      text#ft_v "Edit values in plain text — export PNG, SVG, WebP & 300-DPI PDF." { font: "sans" 16 400; fill: #F8FAFC; }
    }
    qr#ft_qr "https://vernis.dev/infographic" {
      size: 88 88; padding: 6; radius: 11; bg: #FFFFFF; fill: #060912; dot-radius: 0.24;
    }
  }
}
"##;

const TEMPLATE_POSTER: &str = r##"// Vernis Starter Template: Swiss Exhibition Print Poster (1200x1600)
// Print-safe: >= 56px safe margin (>3mm @ 300 DPI), press-safe CMYK charcoal (#1C1E26, TAC <= 285%),
// and >= 26px (>= 6.2pt @ 300 DPI) typography. Audit via: vernis eval poster.vrn --print

canvas 1200x1600 {
  bg: paper-grain(#F4F1EA, 0.04);

  frame#grid_rule {
    position: absolute; x: 60; y: 60; w: 1080; h: 1480;
    stroke: 1.5 inside rgba(28,30,38,0.22);
    role: "decor";
  }

  frame#top_meta {
    position: absolute; x: 88; y: 88; w: 1024;
    display: flex-row; justify: space-between; align: center;

    text#inst "KUNSTHALLE ZURICH" {
      font: "mono" 26 700; tracking: 2.2; fill: #1C1E26;
    }
    text#dates "14 OCT – 18 DEC" {
      font: "mono" 26 700; tracking: 1.8; fill: #C2410C;
    }
  }

  frame#rule_1 {
    position: absolute; x: 88; y: 144; w: 1024; h: 3;
    fill: #1C1E26; role: "decor";
  }

  frame#hero_text {
    position: absolute; x: 88; y: 176; w: 1024;
    display: flex-col; gap: 16;

    text#title "FORM &\nSTRUCTURE" {
      font: "display" 112 800; tracking: -3.4; leading: 0.96;
      fill: #1C1E26; role: "headline";
    }
    text#subtitle "Contemporary brutalist architecture, light studies & algorithmic print design." {
      font: "sans" 28 500; leading: 1.32; fill: #334155;
    }
  }

  frame#arch_stage {
    position: absolute; x: 88; y: 536; w: 1024; h: 664;
    radius: 18; fill: #E7E2D8; stroke: 1.5 inside rgba(28,30,38,0.18);
    clip: true; role: "product";

    frame#ht_layer {
      position: absolute; x: 0; y: 0; w: 1024; h: 664;
      fill: halftone(#E7E2D8, #C8BFA8, 12, 32deg, 0.32);
      opacity: 0.55; role: "decor";
    }
    sculpture#pavilion "prism-arch" {
      position: absolute; anchor: center; w: 94%; h: 94%;
      material: "ceramic"; primary: #E5DDD0; secondary: #C2410C; accent: #334155;
      yaw: 26; pitch: 18; zoom: 1.08; roughness: 0.34;
    }
  }

  frame#footer {
    position: absolute; x: 88; y: 1244; w: 1024; h: 268;
    display: flex-row; justify: space-between; align: end;

    frame#ft_left {
      w: 760; display: flex-col; gap: 14;
      text#hall "GALLERY PAVILION 04 · MAIN ATRIUM" {
        font: "mono" 26 700; tracking: 1.4; fill: #C2410C;
      }
      text#addr "Limmatstrasse 270 · Open Tue–Sun 10:00–19:00" {
        font: "sans" 26 500; fill: #1C1E26;
      }
      barcode#ticket_bc "ZH-2026-EXH04" { w: 260; h: 48; color: #1C1E26; }
    }

    qr#ticket_qr "https://kunsthalle.example/form-structure" {
      size: 168 168; padding: 10; radius: 12;
      bg: #FFFFFF; fill: #1C1E26; dot-radius: 0.18;
    }
  }
}
"##;

const TEMPLATE_KIT: &str = r##"// Vernis Starter Template: Multi-Platform Responsive Social Kit
// Run: vernis kit kit.vrn --presets og,twitter,ig-story,xhs,youtube -o kit_out --pdf campaign.pdf

canvas {{width | 1200}}x{{height | 630}} {
  bg: silk-waves(#050814, #171242, #0284C7, #EC4899, 1.15, 24deg);
  display: flex-col;
  justify: space-between;
  padding: {{pad | 44}};
  gap: {{gap | 20}};

  frame#bg_scrim {
    position: absolute; x: 0; y: 0; w: 100%; h: 100%;
    fill: linear(135deg, rgba(5,8,20,0.84) 0%, rgba(5,8,20,0.62) 55%, rgba(5,8,20,0.44) 100%);
    role: "decor";
  }

  frame#top_bar {
    w: 100%; display: flex-row; justify: space-between; align: center;
    frame#brand_pill {
      radius: 999; padding: 7 16;
      fill: rgba(8,12,24,0.78); stroke: 1 inside rgba(56,189,248,0.58);
      text#brand_txt "CAMPAIGN KIT · VERNIS 4.3" { font: "mono" 12.5 700; tracking: 1.3; fill: #F0F9FF; }
    }
    frame#fmt_pill {
      radius: 999; padding: 7 16;
      fill: rgba(16,185,129,0.22); stroke: 1 inside rgba(52,211,153,0.56);
      text#fmt_txt "{{preset_label | Open Graph}} · {{aspect | 1.91:1}}" { font: "mono" 12.5 700; fill: #A7F3D0; }
    }
  }

  frame#hero_stage {
    w: 100%; grow: 1;
    display: {{layout_dir | flex-row}};
    justify: space-between; align: center; gap: {{gap | 24}};

    frame#copy_col {
      grow: 1; align-self: stretch;
      display: flex-col; justify: center; align: start; gap: 14;

      text#eyebrow "ONE SOURCE · EVERY ASPECT RATIO" {
        shrink: 0; font: "mono" 13 700; tracking: 1.8; fill: #7DD3FC;
      }
      text#headline "SHIP EVERY\nFORMAT FAST." {
        shrink: 0; font: "display" {{title_size | 58}} 800;
        tracking: -2.0; leading: 1.02;
        fill: linear(100deg, #FFFFFF 0%, #E0F2FE 56%, #7DD3FC 100%);
        role: "headline";
      }
      text#body "Automatic Flexbox & Grid reflow across Open Graph, X, YouTube, Xiaohongshu & IG Stories." {
        shrink: 0; font: "sans" {{body_size | 17}} 400; leading: 1.48; fill: #CBD5E1;
      }
    }

    frame#visual_card {
      shrink: 0; w: {{sculpture_size | 320}}; h: {{sculpture_size | 320}};
      radius: 28; smooth: 0.65;
      fill: linear(145deg, rgba(255,255,255,0.12) 0%, rgba(10,14,28,0.68) 100%);
      stroke: 1.4 inside rgba(255,255,255,0.34);
      backdrop-blur: 18 saturate(1.45) refract(12);
      clip: true; role: "product";

      sculpture#orb "torus-knot" {
        position: absolute; anchor: center; w: 92%; h: 92%;
        material: "glass"; primary: #38BDF8; secondary: #8B5CF6; accent: #F472B6;
        yaw: 24; pitch: 26; zoom: 1.12; roughness: 0.13;
      }
    }
  }

  frame#footer {
    w: 100%; radius: 16; padding: 12 20;
    fill: rgba(8,12,24,0.78); stroke: 1 inside rgba(255,255,255,0.22);
    display: flex-row; justify: space-between; align: center;

    text#ft_l "{{width | 1200}} × {{height | 630}} · Responsive Kit" {
      font: "mono" 13 700; fill: #E0F2FE;
    }
    barcode#kit_bc "KIT-4.3-{{preset | og}}" { w: 160; h: 24; color: #F1F5F9; }
  }
}
"##;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsl::parse_scene;
    use crate::eval::{evaluate_scene, evaluate_scene_print, PrintAuditOptions};
    use crate::font::FontRegistry;
    use std::collections::HashMap;
    use std::path::Path;

    #[test]
    fn test_all_six_builtin_templates_compile_and_score_high() {
        assert_eq!(list_templates().len(), 6);
        let fonts = FontRegistry::new_system();
        for tmpl in list_templates() {
            let scene = parse_scene(tmpl.source, &HashMap::new(), Path::new("."))
                .unwrap_or_else(|e| panic!("Template '{}' failed to parse: {e}", tmpl.id));
            let (report, _) = evaluate_scene(&scene, &fonts)
                .unwrap_or_else(|e| panic!("Template '{}' failed to eval: {e}", tmpl.id));
            assert!(
                report.passed && report.score >= 95,
                "Template '{}' scored {}/100 (passed={}): {:?}",
                tmpl.id,
                report.score,
                report.passed,
                report.issues
            );
        }

        // Verify the print-ready `poster` template ALSO passes `--print` prepress audit!
        let poster = get_template("poster").unwrap();
        let scene = parse_scene(poster.source, &HashMap::new(), Path::new(".")).unwrap();
        let (print_rep, _) =
            evaluate_scene_print(&scene, &fonts, PrintAuditOptions::default()).unwrap();
        assert!(
            print_rep.passed && print_rep.score == 100,
            "Starter 'poster' template should pass 300-DPI --print audit at 100/100, got {}/100: {:?}",
            print_rep.score,
            print_rep.issues
        );
    }
}
