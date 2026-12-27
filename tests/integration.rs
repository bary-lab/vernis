use std::collections::HashMap;
use std::path::Path;

use vernis::batch::{run_batch, BatchConfig};
use vernis::codec::svg_export::export_svg;
use vernis::codec::{decode_image_bytes, encode_canvas, ImageFormat};
use vernis::dsl::json::JsonValue;
use vernis::dsl::parse_scene;
use vernis::eval::{autofix_scene, evaluate_scene};
use vernis::font::FontRegistry;
use vernis::grading::Lut3D;
use vernis::mcp::handle_jsonrpc_message;
use vernis::scene::render_scene;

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

    let req = format!(
        r#"{{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{{"name":"vernis_eval","arguments":{{"dsl":"canvas 500x300 {{ bg: #F0F0F0; text#t \"Low contrast headline\" {{ position: absolute; x: 24; y: 40; w: 452; font: \"sans\" 28 700; fill: #FFFFFF; }} }}","autofix":true,"render_path":"{}"}}}}}}"#,
        out_png.display()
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
