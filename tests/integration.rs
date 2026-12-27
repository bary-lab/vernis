use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::sync::Arc;

use vernis::animate::{run_animate, AnimFx, AnimateConfig};
use vernis::batch::{run_batch, BatchConfig};
use vernis::codec::pdf::{encode_pdf, PdfCompression, PdfOptions};
use vernis::codec::svg_export::export_svg;
use vernis::codec::{decode_image_bytes, encode_canvas, ImageFormat};
use vernis::color::Color;
use vernis::dsl::json::{parse_json, JsonValue};
use vernis::dsl::palette::{generate_wcag_palette, PaletteMode};
use vernis::dsl::tokens::{load_design_tokens_file, parse_design_tokens_str};
use vernis::dsl::{parse_scene, parse_scene_with_tokens};
use vernis::eval::{
    autofix_scene, evaluate_scene, evaluate_scene_print, IssueKind, PrintAuditOptions,
};
use vernis::font::FontRegistry;
use vernis::grading::Lut3D;
use vernis::import_html::{import_html_to_vrn, HtmlImportOptions};
use vernis::kit::{run_kit, KitConfig, KitPreset};
use vernis::mcp::handle_jsonrpc_message;
use vernis::scene::{render_scene, Scene};
use vernis::studio::{start_studio_server, StudioConfig};
use vernis::svg_import::parse_svg;
use vernis::templates::{get_template, list_templates};

#[test]
fn integration_external_cube_lut_and_all_output_formats() {
    let tmp = std::env::temp_dir().join("vernis_int_lut");
    let _ = std::fs::create_dir_all(&tmp);
    let cube_path = tmp.join("warm_editorial.cube");
    let lut = Lut3D::from_preset("kodak-portra").unwrap();
    std::fs::write(&cube_path, lut.to_cube_string()).unwrap();

    let dsl = r##"
        canvas 480x270 {
            bg: mesh(#070B18, (0.2 0.3 0.6 rgba(56,189,248,0.45)), (0.8 0.7 0.5 rgba(245,158,11,0.38)));
            display: flex-col;
            padding: 32;
            justify: center;
            |> grade {
                lut: "warm_editorial.cube" 0.6;
                vignette: 0.3 0.6 0.45 #000000;
                grain: 0.02 1.0 mono;
            }
            frame#card {
                radius: 20; smooth: 0.6; padding: 24;
                fill: rgba(15,23,42,0.55);
                stroke: 1.5 inside rgba(255,255,255,0.4);
                backdrop-blur: 18 saturate(1.4);
                text#t "Vernis 外部 .cube 3D LUT 验证" {
                    font: "pingfang" 26 600;
                    fill: #FFFFFF;
                }
            }
        }
    "##;

    let scene = parse_scene(dsl, &HashMap::new(), &tmp).unwrap();
    let fonts = FontRegistry::new_system();
    let out = render_scene(&scene, &fonts).unwrap();

    // Verify PNG, JPEG, WebP roundtrip + SVG vector export
    let png = encode_canvas(&out.canvas, ImageFormat::Png, 92).unwrap();
    let jpg = encode_canvas(&out.canvas, ImageFormat::Jpeg, 90).unwrap();
    let webp = encode_canvas(&out.canvas, ImageFormat::Webp, 90).unwrap();
    let svg = export_svg(&scene, &fonts);

    assert_eq!(decode_image_bytes(&png).unwrap().width, 480);
    assert_eq!(decode_image_bytes(&jpg).unwrap().height, 270);
    assert_eq!(decode_image_bytes(&webp).unwrap().width, 480);
    assert!(svg.contains("<svg ") && svg.contains("Vernis") && svg.contains('验') && svg.contains('证'));

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn integration_embedded_image_compositing_and_blend_mask() {
    let tmp = std::env::temp_dir().join("vernis_int_img");
    let _ = std::fs::create_dir_all(&tmp);
    let fonts = FontRegistry::new_system();

    // Create a crisp source photo PNG first
    let photo_src = r##"
        canvas 256x256 {
            bg: linear(135deg, #F59E0B 0%, #EC4899 55%, #6366F1 100%);
            circle#sun { position: absolute; anchor: center; w: 120; h: 120; fill: #FEF08A; }
        }
    "##;
    let photo_scene = parse_scene(photo_src, &HashMap::new(), &tmp).unwrap();
    let photo_out = render_scene(&photo_scene, &fonts).unwrap();
    let photo_bytes = encode_canvas(&photo_out.canvas, ImageFormat::Png, 92).unwrap();
    std::fs::write(tmp.join("photo.png"), photo_bytes).unwrap();

    // Composite that photo into a clipped squircle frame with alpha mask & blend overlay
    let comp_src = r##"
        canvas 400x300 {
            bg: #080B14;
            frame#card {
                position: absolute; anchor: center; w: 280; h: 200;
                radius: 28; smooth: 0.6; clip: true;
                image#bg_pic "photo.png" { position: absolute; x: 0; y: 0; w: 280; h: 200; fit: cover; }
                frame#tint { position: absolute; x: 0; y: 0; w: 280; h: 200; fill: rgba(15,23,42,0.52); blend: multiply; }
                text#lbl "Photo Composite" {
                    position: absolute; anchor: center;
                    font: "display" 24 700; fill: #FFFFFF;
                }
            }
        }
    "##;
    let scene = parse_scene(comp_src, &HashMap::new(), &tmp).unwrap();
    let (rep, out) = evaluate_scene(&scene, &fonts).unwrap();
    assert!(rep.passed, "Expected composited photo card to pass eval: {:?}", rep.issues);
    assert_eq!(out.canvas.width, 400);

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn integration_mcp_render_and_autofix_roundtrip() {
    let tmp = std::env::temp_dir().join("vernis_int_mcp");
    let _ = std::fs::create_dir_all(&tmp);
    let fonts = FontRegistry::new_system();
    let out_png = tmp.join("mcp_out.png");
    let escaped_path = out_png.to_string_lossy().replace('\\', "\\\\");

    let req = format!(
        r#"{{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{{"name":"vernis_eval","arguments":{{"dsl":"canvas 500x300 {{ bg: #F0F0F0; text#t \"Low contrast headline\" {{ position: absolute; x: 24; y: 40; w: 452; font: \"sans\" 28 700; fill: #FFFFFF; }} }}","autofix":true,"render_path":"{}"}}}}}}"#,
        escaped_path
    );
    let resp = handle_jsonrpc_message(&req, &fonts).unwrap();
    let is_err = resp
        .get("result")
        .and_then(|r| r.get("isError"))
        .and_then(JsonValue::as_bool);
    assert_eq!(is_err, Some(false));
    assert!(out_png.exists(), "MCP vernis_eval should write autofixed PNG");

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn integration_all_four_hero_posters_score_100() {
    let fonts = FontRegistry::new_system();
    let posters = [
        "examples/posters/01_tech_launch_og.vrn",
        "examples/posters/02_ecommerce_product.vrn",
        "examples/posters/03_podcast_album_cover.vrn",
        "examples/posters/04_appstore_mockup.vrn",
        "examples/posters/05_batch_marketing_template.vrn",
        "examples/posters/08_swiss_exhibition_3d.vrn",
        "examples/posters/09_responsive_social_kit.vrn",
        "examples/posters/10_fintech_infographic_charts.vrn",
        "examples/posters/11_html_migrated_og.vrn",
        "examples/posters/12_animated_producthunt_card.vrn",
    ];
    for p in posters {
        let path = Path::new(p);
        let src = std::fs::read_to_string(path).unwrap();
        let scene = parse_scene(&src, &HashMap::new(), path.parent().unwrap()).unwrap();
        let (rep, _) = evaluate_scene(&scene, &fonts).unwrap();
        assert_eq!(
            rep.score, 100,
            "Commercial poster {p} should audit 100/100, got {} with issues: {:?}",
            rep.score, rep.issues
        );
    }
}

#[test]
fn integration_autofix_demo_reaches_100() {
    let fonts = FontRegistry::new_system();
    let path = Path::new("examples/posters/06_autofix_demo.vrn");
    let src = std::fs::read_to_string(path).unwrap();
    let scene = parse_scene(&src, &HashMap::new(), path.parent().unwrap()).unwrap();
    let res = autofix_scene(&scene, &fonts).unwrap();
    assert!(res.before.score <= 40);
    assert_eq!(res.after.score, 100);
    assert!(res.after.passed);
}

#[test]
fn integration_csv_batch_pipeline() {
    let tmp = std::env::temp_dir().join("vernis_int_batch");
    let _ = std::fs::create_dir_all(&tmp);
    let tmpl = tmp.join("t.vrn");
    let data = tmp.join("d.csv");
    std::fs::write(
        &tmpl,
        r##"
        canvas 320x180 {
            bg: {{bg | "#0F172A"}};
            display: flex-col; padding: 24; justify: center;
            text#t {{title | "Default"}} { font: "pingfang" 28 600; fill: #FFFFFF; }
        }
        "##,
    )
    .unwrap();
    std::fs::write(
        &data,
        "id,bg,title\ncard_a,#0F172A,卡片一 Alpha\ncard_b,#1E1B4B,卡片二 Beta\ncard_c,#064E3B,卡片三 Gamma\n",
    )
    .unwrap();

    let fonts = FontRegistry::new_system();
    let sheet = tmp.join("sheet.png");
    let sum = run_batch(
        &BatchConfig {
            template_path: tmpl,
            data_path: data,
            out_dir: tmp.join("out"),
            format: ImageFormat::Webp,
            quality: 90,
            filename_pattern: "{{id}}".into(),
            contact_sheet: Some(sheet.clone()),
            contact_cols: 3,
            pdf_deck: None,
            pdf_options: PdfOptions::default(),
            tokens: HashMap::new(),
        },
        &fonts,
    )
    .unwrap();
    assert_eq!(sum.rendered, 3);
    assert!(sheet.exists());
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn integration_v3_studio_features_and_qr_autofix() {
    let fonts = FontRegistry::new_system();
    // Broken QR (dark modules on dark bg + too small) + 3D card + curved arc + rich spans + SVG icon + bloom
    let dsl = r##"
    canvas 640x420 {
      bg: paper-grain(#101420, 0.04);
      |> grade { bloom: 0.75 14 0.25 #BAE6FD; chromatic: 0.8; sharpen: 0.15 1.0; }
      frame#card {
        position: absolute; x: 40; y: 36; w: 380; h: 200;
        rotate-x: 6; rotate-y: -10; perspective: 1100; sheen: 0.3;
        radius: 20; smooth: 0.6; padding: 24; display: flex-col; gap: 10;
        fill: brushed-metal(#1E293B, #334155, 15deg, 0.6);
        svg#ico "<svg viewBox='0 0 24 24' fill='none' stroke='currentColor' stroke-width='2'><circle cx='12' cy='12' r='9'/></svg>" {
          size: 24 24; fill: #38BDF8;
        }
        text#rich_t "Vernis [#38BDF8 bold 1.15x Studio] **v3**" {
          rich: true; font: "display" 24 700; fill: #FFFFFF;
        }
      }
      text#arc_t "SEAL · 2026" {
        position: absolute; x: 460; y: 40; w: 140; h: 140;
        font: "mono" 11 700; arc-radius: 48; arc-angle: -90; fill: #E2E8F0;
      }
      qr#bad_qr "https://vernis.dev" {
        position: absolute; x: 480; y: 240; size: 32 32;
        fill: #141824;
      }
    }
    "##;
    let scene = parse_scene(dsl, &HashMap::new(), Path::new(".")).unwrap();
    let res = autofix_scene(&scene, &fonts).unwrap();
    assert!(
        res.before.score < 100,
        "Tiny low-contrast QR must be flagged by eval"
    );
    assert_eq!(
        res.after.score, 100,
        "Autofix should heal tiny low-contrast QR to 100/100, got issues: {:?}",
        res.after.issues
    );
}

#[test]
fn integration_v39_sculptures_generative_shaders_liquid_glass_and_barcode() {
    let fonts = FontRegistry::new_system();
    let dsl = r##"
    canvas 640x400 {
      bg: silk-waves(#060812, #1D1542, #38BDF8, #F472B6, 1.2, 24deg);
      frame#c { position: absolute; x: 0; y: 0; w: 640; h: 400; fill: caustics(rgba(0,0,0,0), rgba(125,211,252,0.3), 1.5, 0.8); blend: screen; }
      frame#t { position: absolute; x: 0; y: 0; w: 640; h: 400; fill: topography(rgba(0,0,0,0), rgba(255,255,255,0.12), 1.3, 14, 1.0); }
      frame#r { position: absolute; x: 0; y: 0; w: 640; h: 400; fill: ray-burst(0.7, 0.2, rgba(250,232,196,0.35), 12, 0.1, 0.6); blend: screen; }
      frame#b { position: absolute; x: 0; y: 0; w: 640; h: 400; fill: bokeh(#38BDF8, #F472B6, 14, 10, 32, 7); blend: screen; }
      sculpture#s "headphones" {
        position: absolute; x: 350; y: 40; w: 240; h: 240;
        material: "titanium"; primary: #E5C48F; secondary: #7A5C3E; accent: #FFF2DC;
        yaw: 24; pitch: 8; zoom: 1.05;
      }
      sculpture#s_refl "headphones" {
        position: absolute; x: 350; y: 260; w: 240; h: 240; scale: 1 -1; opacity: 0.45;
        material: "titanium"; primary: #E5C48F; secondary: #7A5C3E; accent: #FFF2DC;
      }
      frame#lg {
        position: absolute; x: 28; y: 44; w: 300; h: 300;
        radius: 26; smooth: 0.65; padding: 24; display: flex-col; justify: space-between;
        fill: rgba(10,14,28,0.62);
        stroke: 1.5 inside rgba(255,255,255,0.55);
        backdrop-blur: 20 saturate(1.5) refract(14);
        text#h "Liquid Glass v3.9" { font: "display" 26 800; fill: #FFFFFF; }
        barcode#bc "VRN-3.9-STUDIO" { w: 210; h: 46; color: #FFFFFF; }
      }
    }
    "##;
    let scene = parse_scene(dsl, &HashMap::new(), Path::new(".")).unwrap();
    let (rep, out) = evaluate_scene(&scene, &fonts).unwrap();
    assert_eq!(rep.score, 100, "v3.9 studio showcase should score 100/100: {:?}", rep.issues);
    assert_eq!(out.canvas.width, 640);
    let svg = export_svg(&scene, &fonts);
    assert!(svg.contains("<path d=\"M") && svg.contains("Liquid Glass v3.9"));
}

#[test]
fn chaos_corrupt_svg_import_no_panic_no_hang() {
    let corrupt_svgs = [
        "",
        "not xml at all",
        "<svg>",
        "<svg viewBox=\"0 0 NaN inf\"><circle cx=\"12\" cy=\"12\" r=\"NaN\"/></svg>",
        "<svg =foo / bar=baz><path d=\"M 0 0 L 10 10\" / /></svg>",
        "<svg><path d=\"M 1e999 0 L 10 10 Z\"/></svg>",
        "<svg><path d=\"Q bad numbers !!!\"/></svg>",
        "<svg><!-- unterminated comment",
        "<svg><rect width=\"-50\" height=\"0\"/><circle r=\"-1\"/><polygon points=\"1\"/></svg>",
        "<svg a=\"unterminated quote",
    ];
    for raw in corrupt_svgs {
        // Must return Err or valid Ok quickly without panicking or looping forever
        let _ = parse_svg(raw);
    }
    assert!(parse_svg("").is_err());
    assert!(parse_svg("<svg><path d=\"M 1e999 0\"/></svg>").is_err());
    assert!(parse_svg("<svg><circle cx=\"5\" cy=\"5\" r=\"NaN\"/></svg>").is_err());

    // Rendering a scene containing corrupt inline SVG and nonexistent SVG file must succeed gracefully
    let fonts = FontRegistry::new_system();
    let dsl = r##"
    canvas 320x200 {
      bg: #0B1020;
      svg#bad_inline "<svg =broken / ><path d='M 1e999 NaN Z'/></svg>" {
        position: absolute; x: 20; y: 20; size: 64 64; fill: #38BDF8;
      }
      svg#missing_file "does_not_exist_12345.svg" {
        position: absolute; x: 100; y: 20; size: 64 64; fill: #F472B6;
      }
      svg#valid_icon "<svg viewBox='0 0 24 24'><circle cx='12' cy='12' r='8' fill='#38BDF8'/></svg>" {
        position: absolute; x: 180; y: 20; size: 64 64;
      }
      text#lbl "SVG Resilience OK" {
        position: absolute; x: 20; y: 120; w: 280;
        font: "sans" 22 700; fill: #FFFFFF;
      }
    }
    "##;
    let scene = parse_scene(dsl, &HashMap::new(), Path::new(".")).unwrap();
    let out = render_scene(&scene, &fonts).unwrap();
    let png = encode_canvas(&out.canvas, ImageFormat::Png, 90).unwrap();
    assert_eq!(decode_image_bytes(&png).unwrap().width, 320);
    let svg = export_svg(&scene, &fonts);
    assert!(svg.starts_with("<svg ") && svg.contains("SVG Resilience OK"));
}

#[test]
fn chaos_invalid_cube_lut_files_rejected_cleanly() {
    let invalid_cubes = [
        "",
        "TITLE \"Empty\"\nLUT_3D_SIZE 2\n",
        "LUT_1D_SIZE 32\n0.0 0.0 0.0\n",
        "LUT_3D_SIZE 0\n",
        "LUT_3D_SIZE 1\n0.0 0.0 0.0\n",
        "LUT_3D_SIZE 512\n0.0 0.0 0.0\n",
        "LUT_3D_SIZE 2\nNaN 0.0 0.0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n",
        "LUT_3D_SIZE 2\ninf 0.0 0.0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n0 0 0\n",
        // Too many entries (9 instead of 8 for size 2)
        "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n0.5 0.5 0.5\n",
        // Non-numeric garbage
        "LUT_3D_SIZE 2\nhello world foo\n",
        // Wrong column count
        "LUT_3D_SIZE 2\n0.1 0.2\n",
    ];
    for (idx, body) in invalid_cubes.iter().enumerate() {
        assert!(
            Lut3D::from_cube_str(body).is_err(),
            "Invalid .cube case #{idx} should fail cleanly"
        );
    }

    // Verify DSL rejects invalid .cube file on disk cleanly without panicking
    let tmp = std::env::temp_dir().join("vernis_chaos_bad_lut");
    let _ = std::fs::create_dir_all(&tmp);
    let bad_path = tmp.join("corrupt.cube");
    std::fs::write(&bad_path, "LUT_3D_SIZE 2\nNaN 0.1 0.2\n").unwrap();

    let dsl = r##"
    canvas 200x200 {
      bg: #111827;
      |> grade { lut: "corrupt.cube" 0.5; }
    }
    "##;
    assert!(parse_scene(dsl, &HashMap::new(), &tmp).is_err());

    let missing_dsl = r##"
    canvas 200x200 {
      bg: #111827;
      |> grade { lut: "missing_lut_999.cube" 0.5; }
    }
    "##;
    assert!(parse_scene(missing_dsl, &HashMap::new(), &tmp).is_err());

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn chaos_zero_and_extreme_canvas_sizes() {
    let fonts = FontRegistry::new_system();

    // Zero & extreme canvases must be rejected cleanly by DSL parser and render_scene
    let bad_dims = [
        "canvas 0x0 { bg: #000000; }",
        "canvas 0x400 { bg: #000000; }",
        "canvas 400x0 { bg: #000000; }",
        "canvas 100000x100000 { bg: #000000; }",
        "canvas 16385x100 { bg: #000000; }",
        "canvas 10000x10000 { bg: #000000; }",
    ];
    for dsl in bad_dims {
        assert!(
            parse_scene(dsl, &HashMap::new(), Path::new(".")).is_err(),
            "Expected canvas rejection for: {dsl}"
        );
    }
    assert!(render_scene(&Scene::new(0, 0), &fonts).is_err());
    assert!(render_scene(&Scene::new(0, 64), &fonts).is_err());
    assert!(render_scene(&Scene::new(64, 0), &fonts).is_err());
    assert!(render_scene(&Scene::new(50_000, 50_000), &fonts).is_err());

    // Extreme-but-valid aspect ratios (1x1, 1x256, 256x1) must render valid PNG & SVG
    for (w, h) in [(1u32, 1u32), (1, 256), (256, 1)] {
        let dsl = format!(
            r##"
            canvas {w}x{h} {{
                bg: linear(135deg, #0F172A, #38BDF8);
                frame#f {{ w: 100%; h: 100%; radius: 4; fill: rgba(255,255,255,0.2); }}
            }}
            "##
        );
        let scene = parse_scene(&dsl, &HashMap::new(), Path::new(".")).unwrap();
        let out = render_scene(&scene, &fonts).unwrap();
        assert_eq!((out.canvas.width, out.canvas.height), (w, h));
        let png = encode_canvas(&out.canvas, ImageFormat::Png, 90).unwrap();
        let dec = decode_image_bytes(&png).unwrap();
        assert_eq!((dec.width, dec.height), (w, h));
        let svg = export_svg(&scene, &fonts);
        assert!(svg.contains(&format!("width=\"{w}\" height=\"{h}\"")));
    }
}

#[test]
fn chaos_nested_flexbox_and_grid_resilience() {
    let fonts = FontRegistry::new_system();

    // Excessive repeat count in CSS Grid must fail cleanly instead of OOM
    let oom_grid = r##"
    canvas 400x300 {
      display: grid;
      cols: repeat(100000, 1fr);
      frame#a { w: 10; h: 10; fill: #FFFFFF; }
    }
    "##;
    assert!(parse_scene(oom_grid, &HashMap::new(), Path::new(".")).is_err());

    // Non-finite float attributes must fail cleanly
    let nan_dsl = r##"
    canvas 400x300 {
      frame#a { x: NaN; y: 10; w: 50; h: 50; fill: #FFFFFF; }
    }
    "##;
    assert!(parse_scene(nan_dsl, &HashMap::new(), Path::new(".")).is_err());

    // Deeply nested flex-row / flex-col / grid / wrap / zero-size / oversized col-span stress test
    let stress_dsl = r##"
    canvas 640x480 {
      bg: #090D1A;
      display: flex-col;
      padding: 16;
      gap: 12;

      frame#empty_flex { display: flex-row; gap: 8; }
      frame#zero_box { w: 0; h: 0; display: grid; cols: 1fr 1fr; }

      frame#outer_grid {
        display: grid;
        cols: repeat(3, 1fr);
        gap: 10;
        w: 608;

        frame#span_overflow {
          col-span: 99;
          padding: 12;
          radius: 12;
          fill: #1E293B;
          display: flex-row;
          wrap: true;
          gap: 8;

          frame#nest_1 {
            display: flex-col; gap: 4; padding: 8; fill: #0F172A; radius: 8;
            frame#nest_2 {
              display: flex-row; gap: 4; padding: 6; fill: #1E1B4B; radius: 6;
              frame#nest_3 {
                display: grid; cols: 24px 160px 1fr; gap: 6;
                text#narrow_wrap "SUPERLONG" { font: "sans" 12 600; fill: #94A3B8; }
                frame#nest_4 {
                  display: flex-col; justify: space-evenly; align: center;
                  text#deep_txt "Deep Nesting OK" { font: "sans" 14 600; fill: #F8FAFC; }
                }
                circle#dot { w: 16; h: 16; fill: #38BDF8; }
              }
            }
          }

          frame#wrap_a { w: 180; h: 40; fill: #0284C7; radius: 8; }
          frame#wrap_b { w: 180; h: 40; fill: #7C3AED; radius: 8; }
          frame#wrap_c { w: 180; h: 40; fill: #059669; radius: 8; }
          frame#wrap_d { w: 180; h: 40; fill: #D97706; radius: 8; }
        }

        frame#c1 { grow: 1; padding: 10; fill: #1E293B; text#t1 "Col 1" { font: "mono" 14 700; fill: #E2E8F0; } }
        frame#c2 { grow: 2; padding: 10; fill: #1E293B; text#t2 "Col 2" { font: "mono" 14 700; fill: #E2E8F0; } }
        frame#c3 { grow: 1; padding: 10; fill: #1E293B; text#t3 "Col 3" { font: "mono" 14 700; fill: #E2E8F0; } }
      }
    }
    "##;

    let scene = parse_scene(stress_dsl, &HashMap::new(), Path::new(".")).unwrap();
    let out = render_scene(&scene, &fonts).unwrap();
    assert!(out.nodes.iter().any(|n| n.id == "deep_txt"));
    let png = encode_canvas(&out.canvas, ImageFormat::Png, 90).unwrap();
    let dec = decode_image_bytes(&png).unwrap();
    assert_eq!((dec.width, dec.height), (640, 480));
    let svg = export_svg(&scene, &fonts);
    assert!(svg.starts_with("<svg ") && svg.contains("Deep Nesting OK") && svg.contains("Col 3"));
}

#[test]
fn cross_platform_macos_font_names_graceful_fallback() {
    // Request explicit macOS font family names (PingFang SC, .SF NS, Avenir Next, Didot, Menlo)
    // across BOTH the host system registry AND a synthetic empty/Latin-only registry (simulating
    // minimal Linux/Windows runners where macOS proprietary fonts do not exist).
    let dsl = r##"
    canvas 520x320 {
      bg: linear(135deg, #070B18, #1E1B4B);
      display: flex-col;
      padding: 24;
      gap: 14;

      text#t_sf "Apple .SF NS Fallback Test" {
        font: ".SF NS" 26 700;
        fill: #FFFFFF;
      }
      text#t_avenir "Avenir Next Display Title" {
        font: "Avenir Next" 24 800;
        fill: #7DD3FC;
      }
      text#t_pingfang "PingFang SC 跨平台回退验证 2026" {
        font: "PingFang SC" 22 600;
        fill: #F8FAFC;
      }
      text#t_didot "Didot Editorial · Menlo Code" {
        font: "Didot" 20 700;
        fill: #FDE68A;
      }
      text#t_mono "Menlo 0123456789" {
        font: "Menlo" 16 600;
        fill: #A7F3D0;
      }
    }
    "##;

    let scene = parse_scene(dsl, &HashMap::new(), Path::new(".")).unwrap();

    // 1. Host system registry (macOS, Linux with DejaVu/Liberation, or Windows with Segoe/Arial)
    let sys_fonts = FontRegistry::new_system();
    assert!(!sys_fonts.faces().is_empty());
    for req_fam in ["PingFang SC", ".SF NS", "Avenir Next", "Didot", "Menlo", "NonExistentFontXYZ"] {
        assert!(
            sys_fonts.resolve(req_fam, 600, false, false).is_some(),
            "Expected graceful fallback for '{req_fam}'"
        );
    }
    let out_sys = render_scene(&scene, &sys_fonts).unwrap();
    let png_sys = encode_canvas(&out_sys.canvas, ImageFormat::Png, 90).unwrap();
    let dec_sys = decode_image_bytes(&png_sys).unwrap();
    assert_eq!((dec_sys.width, dec_sys.height), (520, 320));
    let svg_sys = export_svg(&scene, &sys_fonts);
    assert!(svg_sys.starts_with("<svg ") && svg_sys.contains("Avenir Next Display Title"));

    // 2. Completely empty FontRegistry (zero fonts on system) must still never panic and produce valid PNG & SVG!
    let empty_fonts = FontRegistry::empty();
    let out_empty = render_scene(&scene, &empty_fonts).unwrap();
    let png_empty = encode_canvas(&out_empty.canvas, ImageFormat::Png, 90).unwrap();
    let dec_empty = decode_image_bytes(&png_empty).unwrap();
    assert_eq!((dec_empty.width, dec_empty.height), (520, 320));
    let svg_empty = export_svg(&scene, &empty_fonts);
    assert!(
        svg_empty.starts_with("<svg ")
            && svg_empty.contains(">PingFang SC 跨平台回退验证 2026</tspan>")
    );

    // 3. Simulated Linux/Windows Latin-only FontRegistry (Arial/Georgia/Courier only — no Apple SF/Avenir/PingFang/CJK)
    #[cfg(target_os = "macos")]
    {
        let mut latin_only = FontRegistry::empty();
        for p in [
            "/System/Library/Fonts/Supplemental/Arial.ttf",
            "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
            "/System/Library/Fonts/Supplemental/Georgia.ttf",
            "/System/Library/Fonts/Supplemental/Georgia Bold.ttf",
            "/System/Library/Fonts/Supplemental/Courier New.ttf",
            "/System/Library/Fonts/Supplemental/Courier New Bold.ttf",
        ] {
            let path = Path::new(p);
            if path.exists() {
                let _ = latin_only.register_file(path);
            }
        }
        assert!(!latin_only.faces().is_empty());
        assert!(latin_only.faces().iter().all(|f| !f.supports_cjk));
        for req_fam in ["PingFang SC", ".SF NS", "Avenir Next", "Didot", "Menlo"] {
            assert!(
                latin_only.resolve(req_fam, 700, false, false).is_some(),
                "Latin-only registry must gracefully resolve macOS font '{req_fam}'"
            );
        }
        let out_lat = render_scene(&scene, &latin_only).unwrap();
        let png_lat = encode_canvas(&out_lat.canvas, ImageFormat::Png, 90).unwrap();
        assert_eq!(decode_image_bytes(&png_lat).unwrap().width, 520);

        // Verify ALL showcase posters & autofix demo pass under Latin-only non-macOS font metrics too!
        for p in [
            "examples/posters/01_tech_launch_og.vrn",
            "examples/posters/02_ecommerce_product.vrn",
            "examples/posters/03_podcast_album_cover.vrn",
            "examples/posters/04_appstore_mockup.vrn",
            "examples/posters/05_batch_marketing_template.vrn",
            "examples/posters/08_swiss_exhibition_3d.vrn",
            "examples/posters/09_responsive_social_kit.vrn",
            "examples/posters/10_fintech_infographic_charts.vrn",
            "examples/posters/11_html_migrated_og.vrn",
            "examples/posters/12_animated_producthunt_card.vrn",
        ] {
            let path = Path::new(p);
            let src = std::fs::read_to_string(path).unwrap();
            let sc = parse_scene(&src, &HashMap::new(), path.parent().unwrap()).unwrap();
            let (rep, _) = evaluate_scene(&sc, &latin_only).unwrap();
            assert_eq!(
                rep.score, 100,
                "Poster {p} should score 100/100 under Latin-only Linux/Windows font metrics, got {} with issues: {:?}",
                rep.score, rep.issues
            );
        }
        let autofix_p = Path::new("examples/posters/06_autofix_demo.vrn");
        let autofix_src = std::fs::read_to_string(autofix_p).unwrap();
        let autofix_sc =
            parse_scene(&autofix_src, &HashMap::new(), autofix_p.parent().unwrap()).unwrap();
        let res = autofix_scene(&autofix_sc, &latin_only).unwrap();
        assert!(res.before.score <= 40);
        assert_eq!(
            res.after.score, 100,
            "Autofix demo should reach 100/100 under Latin-only Linux/Windows fonts, got {:?}",
            res.after.issues
        );
    }
}

#[test]
fn integration_pdf_17_print_export_with_bleed_and_crop_marks() {
    let fonts = FontRegistry::new_system();
    let dsl = r##"
    canvas 360x480 {
      bg: linear(145deg, #090D1A, #1E1B4B);
      display: flex-col;
      padding: 36;
      justify: space-between;
      text#h "Vernis 4.1 Print PDF" { font: "display" 34 800; fill: #FFFFFF; }
      frame#card {
        padding: 20; radius: 16; smooth: 0.6;
        fill: rgba(255,255,255,0.12);
        stroke: 1.5 inside rgba(255,255,255,0.45);
        text#b "300 DPI Full-Bleed + ISO Crop Marks" { font: "sans" 16 600; fill: #E0F2FE; }
      }
    }
    "##;
    let scene = parse_scene(dsl, &HashMap::new(), Path::new(".")).unwrap();
    let out = render_scene(&scene, &fonts).unwrap();

    // 1. Lossless Flate PDF 1.7 with 36px bleed + ISO crop marks
    let pdf_flate = encode_pdf(
        &out.canvas,
        &PdfOptions {
            dpi: 300.0,
            bleed_px: 36.0,
            crop_marks: true,
            compression: PdfCompression::Flate,
            title: Some("Vernis Print Proof".into()),
        },
    )
    .unwrap();
    assert!(pdf_flate.starts_with(b"%PDF-1.7\n"));
    let s = String::from_utf8_lossy(&pdf_flate);
    assert!(s.contains("/Filter /FlateDecode"));
    assert!(s.contains("/Width 432 /Height 552")); // 360+72 x 480+72
    assert!(s.contains("/MediaBox [0 0 "));
    assert!(s.contains("/BleedBox ["));
    assert!(s.contains("/TrimBox ["));
    assert!(s.contains(" l S") && s.contains(" c S") && s.contains(" RG"));
    assert!(s.contains("xref\n0 7\n") && s.ends_with("%%EOF\n"));

    // 2. DCT (JPEG) PDF 1.7 without crop marks
    let pdf_dct = encode_pdf(
        &out.canvas,
        &PdfOptions {
            dpi: 300.0,
            bleed_px: 0.0,
            crop_marks: false,
            compression: PdfCompression::Jpeg(90),
            title: None,
        },
    )
    .unwrap();
    assert!(pdf_dct.starts_with(b"%PDF-1.7\n"));
    let sd = String::from_utf8_lossy(&pdf_dct);
    assert!(sd.contains("/Filter /DCTDecode") && sd.contains("/Width 360 /Height 480"));
    assert!(sd.ends_with("%%EOF\n"));
}

#[test]
fn integration_hidpi_retina_scaling_2x_and_3x() {
    let fonts = FontRegistry::new_system();
    let dsl = r##"
    canvas 240x140 {
      bg: linear(135deg, #060912, #1D1542);
      display: flex-col;
      padding: 20;
      justify: center;
      gap: 8;
      frame#badge {
        radius: 12; smooth: 0.6; padding: 10 14;
        fill: rgba(56,189,248,0.22);
        stroke: 1 inside #38BDF8;
        text#lbl "Retina @2x/@3x" { font: "display" 20 800; fill: #FFFFFF; }
      }
    }
    "##;
    let base = parse_scene(dsl, &HashMap::new(), Path::new(".")).unwrap();

    // Invalid scales must error cleanly
    assert!(base.scaled(0.0).is_err());
    assert!(base.scaled(-2.0).is_err());
    assert!(base.scaled(f32::NAN).is_err());
    assert!(base.scaled(32.0).is_err());

    for (factor, ew, eh) in [(2.0f32, 480u32, 280u32), (3.0f32, 720u32, 420u32)] {
        let sc = base.scaled(factor).unwrap();
        assert_eq!((sc.width, sc.height), (ew, eh));
        let out = render_scene(&sc, &fonts).unwrap();
        let png = encode_canvas(&out.canvas, ImageFormat::Png, 92).unwrap();
        let dec = decode_image_bytes(&png).unwrap();
        assert_eq!((dec.width, dec.height), (ew, eh));
        let svg = export_svg(&sc, &fonts);
        assert!(svg.contains(&format!("width=\"{ew}\" height=\"{eh}\"")));
    }
}

#[test]
fn integration_responsive_social_kit_multi_size_and_eval() {
    let tmp = std::env::temp_dir().join("vernis_int_kit");
    let _ = std::fs::remove_dir_all(&tmp);
    let _ = std::fs::create_dir_all(&tmp);
    let fonts = FontRegistry::new_system();

    // Fast lightweight responsive template exercising og (landscape), twitter (ultra-wide),
    // and ig-story (tall portrait) + contact sheet + autofix + PDF output!
    let tmpl = tmp.join("resp.vrn");
    std::fs::write(
        &tmpl,
        r##"
        canvas {{width | 600}}x{{height | 315}} {
          bg: linear(135deg, #070B18, #1E1B4B);
          display: flex-col;
          justify: space-between;
          padding: 36;
          gap: 16;

          text#hdr "{{preset_label | Open Graph}} · {{aspect | 1.91:1}}" {
            shrink: 0;
            font: "mono" 14 700; fill: #7DD3FC;
          }

          frame#stage {
            w: 100%; grow: 1;
            display: {{layout_dir | flex-row}};
            justify: space-between; align: center; gap: 20;

            frame#copy {
              grow: 1; align-self: stretch;
              display: flex-col; justify: center; gap: 10;
              text#title "VERNIS KIT" { shrink: 0; font: "display" 42 800; fill: #FFFFFF; }
              text#sub "Responsive multi-platform export" { shrink: 0; font: "sans" 18 500; fill: #CBD5E1; }
            }

            frame#card {
              shrink: 0; w: 180; h: 180; radius: 20; smooth: 0.6;
              fill: linear(135deg, #38BDF8, #6366F1);
            }
          }
        }
        "##,
    )
    .unwrap();

    let sheet = tmp.join("kit_sheet.png");
    let presets = KitPreset::parse_list("og,twitter,ig-story").unwrap();
    let summary = run_kit(
        &KitConfig {
            template_path: tmpl.clone(),
            presets,
            out_dir: tmp.join("pngs"),
            format: ImageFormat::Png,
            quality: 90,
            scale: 1.0,
            autofix: true,
            params: HashMap::new(),
            tokens: HashMap::new(),
            contact_sheet: Some(sheet.clone()),
            pdf_book: Some(tmp.join("campaign_book.pdf")),
            pdf_options: PdfOptions {
                bleed_px: 12.0,
                crop_marks: true,
                ..Default::default()
            },
        },
        &fonts,
    )
    .unwrap();

    assert_eq!(summary.items.len(), 3);
    assert_eq!((summary.items[0].rendered_width, summary.items[0].rendered_height), (1200, 630));
    assert_eq!((summary.items[1].rendered_width, summary.items[1].rendered_height), (1500, 500));
    assert_eq!((summary.items[2].rendered_width, summary.items[2].rendered_height), (1080, 1920));
    for item in &summary.items {
        assert!(item.output_path.exists());
        assert_eq!(item.eval_score, Some(100), "Preset {} should score 100/100", item.preset.id);
        let bytes = std::fs::read(&item.output_path).unwrap();
        let dec = decode_image_bytes(&bytes).unwrap();
        assert_eq!((dec.width, dec.height), (item.rendered_width, item.rendered_height));
    }
    assert!(sheet.exists());
    let sheet_dec = decode_image_bytes(&std::fs::read(&sheet).unwrap()).unwrap();
    assert!(sheet_dec.width >= 2000 && sheet_dec.height >= 600);

    // Verify multi-page campaign book PDF 1.7 generated by `run_kit` has 3 distinct pages
    let book_path = summary.pdf_book.expect("Expected multi-page campaign PDF book");
    let book_bytes = std::fs::read(&book_path).unwrap();
    assert!(book_bytes.starts_with(b"%PDF-1.7\n"));
    let book_txt = String::from_utf8_lossy(&book_bytes);
    assert!(book_txt.contains("/Count 3") && book_txt.matches("/Type /Page ").count() == 3);
    assert!(book_txt.contains("/TrimBox [") && book_txt.ends_with("%%EOF\n"));

    // Also verify PDF kit export with crop marks
    let pdf_sum = run_kit(
        &KitConfig {
            template_path: tmpl,
            presets: KitPreset::parse_list("400x300").unwrap(),
            out_dir: tmp.join("pdfs"),
            format: ImageFormat::Pdf,
            quality: 90,
            scale: 1.0,
            autofix: false,
            params: HashMap::new(),
            tokens: HashMap::new(),
            contact_sheet: None,
            pdf_book: None,
            pdf_options: PdfOptions {
                bleed_px: 12.0,
                crop_marks: true,
                ..Default::default()
            },
        },
        &fonts,
    )
    .unwrap();
    let pdf_bytes = std::fs::read(&pdf_sum.items[0].output_path).unwrap();
    assert!(pdf_bytes.starts_with(b"%PDF-1.7\n"));

    let _ = std::fs::remove_dir_all(&tmp);
}

fn http_request(addr: SocketAddr, method: &str, path: &str, body: &[u8]) -> (u16, String, Vec<u8>) {
    let mut stream = TcpStream::connect(addr).unwrap();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(req.as_bytes()).unwrap();
    if !body.is_empty() {
        stream.write_all(body).unwrap();
    }
    stream.flush().unwrap();

    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    let split = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .expect("Missing HTTP header/body separator");
    let head = String::from_utf8_lossy(&raw[..split]).to_string();
    let status: u16 = head
        .lines()
        .next()
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let payload = raw[split + 4..].to_vec();
    (status, head, payload)
}

#[test]
fn integration_live_studio_http_server_autofix_and_exports() {
    let tmp = std::env::temp_dir().join("vernis_int_studio");
    let _ = std::fs::remove_dir_all(&tmp);
    let _ = std::fs::create_dir_all(&tmp);
    let vrn_path = tmp.join("live_test.vrn");

    // Start with a low-contrast poster so /api/autofix visibly heals it!
    std::fs::write(
        &vrn_path,
        r##"
        canvas 420x240 {
          bg: #EFEFEF;
          text#t "Studio Live Test" {
            position: absolute; x: 24; y: 40; w: 372;
            font: "sans" 28 700; fill: #FFFFFF;
          }
        }
        "##,
    )
    .unwrap();

    let fonts = Arc::new(FontRegistry::new_system());
    let mut handle = start_studio_server(&StudioConfig::new(vrn_path.clone(), 0), fonts).unwrap();
    let addr = handle.addr;
    assert_ne!(addr.port(), 0);

    // 1. GET / -> Studio HTML IDE
    let (st, _, body) = http_request(addr, "GET", "/", b"");
    assert_eq!(st, 200);
    let html = String::from_utf8_lossy(&body);
    assert!(html.contains("Vernis Studio") && html.contains("/api/autofix"));

    // 2. GET /api/state -> initial failing WCAG eval
    let (st, _, body) = http_request(addr, "GET", "/api/state", b"");
    assert_eq!(st, 200);
    let state_json = parse_json(std::str::from_utf8(&body).unwrap()).unwrap();
    assert_eq!(
        state_json
            .get("eval")
            .and_then(|e| e.get("passed"))
            .and_then(JsonValue::as_bool),
        Some(false)
    );

    // 3. GET /api/preview.png & ?debug=1 -> valid decodable PNGs
    let (st, _, png_bytes) = http_request(addr, "GET", "/api/preview.png", b"");
    assert_eq!(st, 200);
    assert_eq!(decode_image_bytes(&png_bytes).unwrap().width, 420);
    let (st, _, dbg_bytes) = http_request(addr, "GET", "/api/preview.png?debug=1", b"");
    assert_eq!(st, 200);
    assert_eq!(decode_image_bytes(&dbg_bytes).unwrap().height, 240);

    // 4. POST /api/autofix -> heals contrast to 100/100 PASS
    let (st, _, body) = http_request(addr, "POST", "/api/autofix", b"");
    assert_eq!(st, 200);
    let fix_json = parse_json(std::str::from_utf8(&body).unwrap()).unwrap();
    assert_eq!(
        fix_json
            .get("after")
            .and_then(|e| e.get("passed"))
            .and_then(JsonValue::as_bool),
        Some(true)
    );

    // 5. 1-click Exports: SVG, WebP, Retina 2x PNG, and Print PDF 1.7 with crop marks
    let (st, _, svg_bytes) = http_request(addr, "GET", "/api/export?format=svg", b"");
    assert_eq!(st, 200);
    assert!(String::from_utf8_lossy(&svg_bytes).contains("Studio Live Test"));

    let (st, _, webp_bytes) = http_request(addr, "GET", "/api/export?format=webp", b"");
    assert_eq!(st, 200);
    assert_eq!(decode_image_bytes(&webp_bytes).unwrap().width, 420);

    let (st, _, retina_bytes) = http_request(addr, "GET", "/api/export?format=png&scale=2", b"");
    assert_eq!(st, 200);
    assert_eq!(decode_image_bytes(&retina_bytes).unwrap().width, 840);

    let (st, _, pdf_bytes) = http_request(
        addr,
        "GET",
        "/api/export?format=pdf&bleed=24&crop_marks=1",
        b"",
    );
    assert_eq!(st, 200);
    assert!(pdf_bytes.starts_with(b"%PDF-1.7\n"));
    assert!(String::from_utf8_lossy(&pdf_bytes).contains("/TrimBox"));

    // 6. POST /api/render?save=1 -> updates live DSL & saves to disk
    let clean_dsl = br##"canvas 360x200 { bg: #0B1020; display: flex-col; padding: 24; justify: center; text#ok "Saved From Studio" { font: "sans" 24 700; fill: #FFFFFF; } }"##;
    let (st, _, body) = http_request(addr, "POST", "/api/render?save=1", clean_dsl);
    assert_eq!(st, 200);
    let saved_json = parse_json(std::str::from_utf8(&body).unwrap()).unwrap();
    assert_eq!(
        saved_json
            .get("eval")
            .and_then(|e| e.get("score"))
            .and_then(JsonValue::as_f64),
        Some(100.0)
    );
    assert!(std::fs::read_to_string(&vrn_path).unwrap().contains("Saved From Studio"));

    // 7. GET /api/poll -> returns valid revision JSON
    let (st, _, body) = http_request(addr, "GET", "/api/poll", b"");
    assert_eq!(st, 200);
    let poll_json = parse_json(std::str::from_utf8(&body).unwrap()).unwrap();
    assert!(poll_json.get("revision").and_then(JsonValue::as_f64).unwrap() >= 3.0);

    handle.shutdown();
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn integration_v42_vector_charts_w3c_tokens_and_multipage_batch_pdf() {
    let tmp = std::env::temp_dir().join("vernis_int_v42");
    let _ = std::fs::remove_dir_all(&tmp);
    let _ = std::fs::create_dir_all(&tmp);
    let fonts = FontRegistry::new_system();

    // 1. Verify W3C Design Tokens file + CLI `--tokens` preload + malformed token resilience
    let tokens_path = Path::new("examples/tokens/fintech_brand.json");
    let preloaded = load_design_tokens_file(tokens_path).unwrap();
    assert_eq!(preloaded.get("color_brand_primary").map(String::as_str), Some("#38BDF8"));
    assert_eq!(preloaded.get("radius_card").map(String::as_str), Some("26"));
    assert!(parse_design_tokens_str(r#"{"x":{"$value":"{x}"}}"#).is_err());

    // 2. Render all 4 chart types (including unquoted shorthand `chart bar#id` and horizontal bars)
    //    using preloaded W3C Design Tokens, verifying PNG, WebP, SVG, and PDF output!
    let chart_dsl = r##"
    canvas 640x420 {
      bg: $color_surface_canvas;
      display: grid;
      cols: 1fr 1fr;
      padding: 20;
      gap: 16;

      chart bar#vbars {
        values: 25 50 75 100;
        labels: "Q1" "Q2" "Q3" "Q4";
        fill: linear(180deg, $color_brand_primary, $color_brand_secondary);
        bar-radius: $radius_bar;
      }

      chart#hbars "bar" {
        orientation: horizontal;
        values: 88 64 42;
        labels: "GPU" "CPU" "IO";
        colors: $color_brand_primary $color_brand_violet $color_brand_emerald;
      }

      chart sparkline#trend {
        values: 10 22 18 44 68 95;
        fill: linear(90deg, $color_brand_primary, $color_brand_rose);
        thickness: 3.0;
        area-opacity: 0.32;
      }

      frame#radial_pair {
        display: flex-row; justify: space-evenly; align: center;
        chart ring#kpi {
          w: 130; h: 130;
          values: 92;
          thickness: 12;
          fill: $color_brand_emerald;
          center-label: "92%";
          center-sub: "SLA";
        }
        chart donut#mix {
          w: 130; h: 130;
          values: 50 30 20;
          colors: $color_brand_primary $color_brand_violet $color_brand_rose;
          thickness: 18;
          gap: 4;
          center-label: "$4B";
        }
      }
    }
    "##;

    let scene = parse_scene_with_tokens(chart_dsl, &HashMap::new(), &preloaded, &tmp).unwrap();
    let out = render_scene(&scene, &fonts).unwrap();
    let png = encode_canvas(&out.canvas, ImageFormat::Png, 92).unwrap();
    let webp = encode_canvas(&out.canvas, ImageFormat::Webp, 90).unwrap();
    assert_eq!(decode_image_bytes(&png).unwrap().width, 640);
    assert_eq!(decode_image_bytes(&webp).unwrap().height, 420);

    let svg = export_svg(&scene, &fonts);
    assert!(
        svg.starts_with("<svg ")
            && svg.contains("<path d=\"M")
            && svg.contains("Q4")
            && svg.contains("92%")
            && svg.contains("$4B")
    );

    // 3. Multi-page PDF deck from `run_batch` (`--pdf deck.pdf`)
    let tmpl = tmp.join("card.vrn");
    let data = tmp.join("rows.csv");
    let deck_pdf = tmp.join("deck.pdf");
    std::fs::write(
        &tmpl,
        r##"
        canvas 320x200 {
          bg: $color_surface_canvas;
          display: flex-col; padding: 20; justify: space-between;
          text#t {{title | "Card"}} { font: "display" 24 800; fill: #FFFFFF; }
          chart ring#r { w: 90; h: 90; values: {{pct | 80}}; fill: $color_brand_primary; center-label: {{pct_lbl | "80%"}}; }
        }
        "##,
    )
    .unwrap();
    std::fs::write(
        &data,
        "id,title,pct,pct_lbl\np1,Slide One,72,72%\np2,Slide Two,88,88%\np3,Slide Three,96,96%\n",
    )
    .unwrap();

    let bsum = run_batch(
        &BatchConfig {
            template_path: tmpl,
            data_path: data,
            out_dir: tmp.join("batch_pngs"),
            format: ImageFormat::Png,
            quality: 90,
            filename_pattern: "{{id}}".into(),
            contact_sheet: None,
            contact_cols: 3,
            pdf_deck: Some(deck_pdf.clone()),
            pdf_options: PdfOptions {
                bleed_px: 10.0,
                crop_marks: true,
                ..Default::default()
            },
            tokens: preloaded,
        },
        &fonts,
    )
    .unwrap();
    assert_eq!(bsum.rendered, 3);
    assert!(deck_pdf.exists());
    let deck_bytes = std::fs::read(&deck_pdf).unwrap();
    assert!(deck_bytes.starts_with(b"%PDF-1.7\n"));
    let deck_txt = String::from_utf8_lossy(&deck_bytes);
    assert!(deck_txt.contains("/Count 3") && deck_txt.matches("/Type /Page ").count() == 3);
    assert!(deck_txt.contains(" l S") && deck_txt.ends_with("%%EOF\n"));

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn integration_v43_html_import_templates_and_print_prepress() {
    let fonts = FontRegistry::new_system();

    // 1. Live HTML -> .vrn import of Showcase #11 (`examples/html/satori_migration_card.html`)
    let html_src = std::fs::read_to_string("examples/html/satori_migration_card.html").unwrap();
    let imported_vrn = import_html_to_vrn(
        &html_src,
        &HtmlImportOptions {
            size: Some((1200, 630)),
        },
    )
    .unwrap();
    assert!(imported_vrn.contains("canvas 1200x630"));
    assert!(imported_vrn.contains("display: grid;"));
    assert!(imported_vrn.contains("svg#"));

    let imported_scene = parse_scene(&imported_vrn, &HashMap::new(), Path::new(".")).unwrap();
    let (rep, out) = evaluate_scene(&imported_scene, &fonts).unwrap();
    assert_eq!(
        rep.score, 100,
        "Imported Satori HTML card should score 100/100, got {} with issues: {:?}",
        rep.score, rep.issues
    );
    let png = encode_canvas(&out.canvas, ImageFormat::Png, 92).unwrap();
    assert_eq!(decode_image_bytes(&png).unwrap().width, 1200);

    // 2. Built-in 6 commercial starter templates + kit template responsiveness
    assert_eq!(list_templates().len(), 6);
    for id in ["og", "product", "appstore", "infographic", "poster", "kit"] {
        let tmpl = get_template(id).unwrap_or_else(|| panic!("Missing starter template '{id}'"));
        let sc = parse_scene(tmpl.source, &HashMap::new(), Path::new(".")).unwrap();
        let (eval_rep, _) = evaluate_scene(&sc, &fonts).unwrap();
        assert!(
            eval_rep.passed && eval_rep.score >= 95,
            "Starter template '{id}' failed eval ({}/100): {:?}",
            eval_rep.score,
            eval_rep.issues
        );
    }

    // Verify `kit` starter template reflows cleanly across landscape + vertical portrait
    let tmp = std::env::temp_dir().join("vernis_int_v43_kit");
    let _ = std::fs::remove_dir_all(&tmp);
    let _ = std::fs::create_dir_all(&tmp);
    let kit_vrn = tmp.join("kit.vrn");
    std::fs::write(&kit_vrn, get_template("kit").unwrap().source).unwrap();
    let kit_sum = run_kit(
        &KitConfig {
            template_path: kit_vrn,
            presets: KitPreset::parse_list("og,ig-story").unwrap(),
            out_dir: tmp.join("out"),
            format: ImageFormat::Png,
            quality: 90,
            scale: 1.0,
            autofix: true,
            params: HashMap::new(),
            tokens: HashMap::new(),
            contact_sheet: None,
            pdf_book: None,
            pdf_options: PdfOptions::default(),
        },
        &fonts,
    )
    .unwrap();
    assert_eq!(kit_sum.items.len(), 2);
    assert_eq!(kit_sum.items[0].eval_score, Some(100));
    assert_eq!(kit_sum.items[1].eval_score, Some(100));
    let _ = std::fs::remove_dir_all(&tmp);

    // 3. Print Prepress CMYK TAC, safe-zone, micro-text & resolution audit
    let poster_sc =
        parse_scene(get_template("poster").unwrap().source, &HashMap::new(), Path::new(".")).unwrap();
    let (clean_print, _) =
        evaluate_scene_print(&poster_sc, &fonts, PrintAuditOptions::default()).unwrap();
    assert_eq!(
        clean_print.score, 100,
        "Print starter poster should score 100/100 in --print mode: {:?}",
        clean_print.issues
    );
    assert!(clean_print.to_json().get("print_prepress").is_some());

    // Verify low-DPI + TAC > 300% + safe-zone + micro-text triggers all fire cleanly
    let bad_print_dsl = r##"
    canvas 400x300 {
      bg: #000000;
      text#micro "Tiny edge text" {
        position: absolute; x: 6; y: 6; w: 200;
        font: "sans" 10 400; fill: #FFFFFF;
      }
    }
    "##;
    let bad_sc = parse_scene(bad_print_dsl, &HashMap::new(), Path::new(".")).unwrap();
    let (bad_print, _) = evaluate_scene_print(
        &bad_sc,
        &fonts,
        PrintAuditOptions {
            dpi: 300.0,
            bleed_mm: 3.0,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(!bad_print.passed);
    assert!(bad_print.issues.iter().any(|i| i.kind == IssueKind::PrintLowResolution));
    assert!(bad_print.issues.iter().any(|i| i.kind == IssueKind::PrintSafeZoneViolation));
    assert!(bad_print.issues.iter().any(|i| i.kind == IssueKind::PrintInkLimitExceeded));
    assert!(bad_print.issues.iter().any(|i| i.kind == IssueKind::PrintMicroText));

    // 4. Verify one-command verified installer scripts exist and target bary-lab/vernis
    let sh = std::fs::read_to_string("install.sh").unwrap();
    let ps1 = std::fs::read_to_string("install.ps1").unwrap();
    assert!(sh.contains("bary-lab/vernis") && sh.contains("SHA256SUMS.txt") && sh.contains("--lite"));
    assert!(sh.contains("--retry 3 --retry-delay 1"));
    assert!(ps1.contains("bary-lab/vernis") && ps1.contains("SHA256SUMS.txt") && ps1.contains("-Lite"));
}

#[test]
fn integration_v44_animate_apng_gif_palette_and_markdown() {
    let fonts = FontRegistry::new_system();
    let tmp = std::env::temp_dir().join("vernis_int_v44");
    let _ = std::fs::remove_dir_all(&tmp);
    let _ = std::fs::create_dir_all(&tmp);

    // 1. Verify `@palette` guarantees WCAG >= 4.5:1 across 10 arbitrary seed hexes in dark & light modes
    for hex in [
        "#6366F1", "#0EA5E9", "#10B981", "#F59E0B", "#EF4444",
        "#EC4899", "#FFFF00", "#14B8A6", "#111827", "#F9FAFB",
    ] {
        let seed = Color::parse(hex).unwrap();
        for mode in [PaletteMode::Dark, PaletteMode::Light] {
            let p = generate_wcag_palette(seed, mode);
            assert!(p.text.contrast_ratio(p.bg) >= 7.0);
            assert!(p.muted.contrast_ratio(p.surface) >= 4.5);
            assert!(p.accent.contrast_ratio(p.surface) >= 4.5);
            assert!(p.on_accent.contrast_ratio(p.accent) >= 4.5);
        }
    }

    // 2. Parse & render a `.vrn` driven by `@palette` + rich `markdown` across PNG, WebP, SVG & PDF 1.7
    let dsl = r##"
    @palette #10B981 mode=light;
    canvas 560x320 {
      bg: $bg;
      display: flex-col;
      padding: 24;
      gap: 14;
      markdown#md "# Release Notes\n- **Native** *Markdown* card with `APNG` & `GIF89a`\n- Verified `@palette` WCAG contrast" {
        w: 100%;
        radius: 16; padding: 18;
        bg: $surface;
        stroke: 1 inside $border;
        font: "sans" 16 400;
        color: $muted;
        heading-color: $text;
        bold-color: $text;
        accent: $accent;
        code-bg: $accent_soft;
        code-color: $accent;
      }
    }
    "##;
    let scene = parse_scene(dsl, &HashMap::new(), &tmp).unwrap();
    let out = render_scene(&scene, &fonts).unwrap();
    assert_eq!(decode_image_bytes(&encode_canvas(&out.canvas, ImageFormat::Png, 90).unwrap()).unwrap().width, 560);
    assert_eq!(decode_image_bytes(&encode_canvas(&out.canvas, ImageFormat::Webp, 90).unwrap()).unwrap().height, 320);
    let pdf = encode_pdf(&out.canvas, &PdfOptions::default()).unwrap();
    assert!(pdf.starts_with(b"%PDF-1.7\n"));
    let svg = export_svg(&scene, &fonts);
    assert!(
        svg.contains("Release Notes")
            && svg.contains("<circle ")
            && svg.contains("<rect ")
            && svg.contains("APNG")
            && svg.contains("font-style=\"italic\"")
    );

    // 3. End-to-end `run_animate` -> APNG + GIF89a + storyboard `--sheet`
    let anim_vrn = tmp.join("anim.vrn");
    std::fs::write(
        &anim_vrn,
        r##"
        @palette #6366F1 mode=dark;
        canvas 200x120 {
          bg: silk-waves($bg, #1C1954, #4F46E5, #EC4899, 1.1, 20deg);
          sculpture#orb "torus-knot" {
            position: absolute; anchor: center; w: 72; h: 72;
            material: "glass"; primary: $accent; secondary: #38BDF8; accent: #F472B6;
            role: "product";
          }
        }
        "##,
    )
    .unwrap();

    let apng_out = tmp.join("teaser.apng");
    let sheet_out = tmp.join("sheet.png");
    let sum_apng = run_animate(
        &AnimateConfig {
            scene_path: anim_vrn.clone(),
            output_path: apng_out.clone(),
            frames: 6,
            fps: 12,
            fx: AnimFx::Orbit,
            scale: 1.0,
            sheet_path: Some(sheet_out.clone()),
            params: HashMap::new(),
            tokens: HashMap::new(),
        },
        &fonts,
    )
    .unwrap();
    assert_eq!(sum_apng.frames, 6);
    let apng_bytes = std::fs::read(&apng_out).unwrap();
    assert!(apng_bytes.windows(4).any(|w| w == b"acTL"));
    assert!(apng_bytes.windows(4).any(|w| w == b"fcTL"));
    assert!(apng_bytes.windows(4).any(|w| w == b"fdAT"));
    assert!(decode_image_bytes(&std::fs::read(&sheet_out).unwrap()).unwrap().width > 1000);

    let gif_out = tmp.join("teaser.gif");
    let sum_gif = run_animate(
        &AnimateConfig {
            scene_path: anim_vrn,
            output_path: gif_out.clone(),
            frames: 4,
            fps: 10,
            fx: AnimFx::Shimmer,
            scale: 1.0,
            sheet_path: None,
            params: HashMap::new(),
            tokens: HashMap::new(),
        },
        &fonts,
    )
    .unwrap();
    assert_eq!(sum_gif.frames, 4);
    let gif_bytes = std::fs::read(&gif_out).unwrap();
    assert!(gif_bytes.starts_with(b"GIF89a"));
    assert!(gif_bytes.windows(11).any(|w| w == b"NETSCAPE2.0"));
    assert_eq!(*gif_bytes.last().unwrap(), 0x3B);

    let _ = std::fs::remove_dir_all(&tmp);
}
