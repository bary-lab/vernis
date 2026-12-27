//! Pure-Rust print-ready PDF 1.7 exporter (zero external dependencies beyond existing codecs).
//! Supports lossless Flate (zlib) and JPEG (DCT) 300-DPI-ready image embedding, automatic edge-clamped
//! full-bleed expansion (`--bleed`), `/MediaBox` / `/BleedBox` / `/TrimBox` geometry, and crisp ISO
//! vector trim/crop marks + registration target crosshairs (`--crop-marks`).

use std::fmt::Write as _;

use crate::canvas::Canvas;
use crate::codec::jpeg::encode_jpeg;
use crate::error::{Result, VernisError};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PdfCompression {
    #[default]
    Flate,
    Jpeg(u8),
}

#[derive(Debug, Clone)]
pub struct PdfOptions {
    /// Physical print resolution in DPI (default `300.0` -> `72.0 / 300.0 = 0.24 pt/px`).
    pub dpi: f32,
    /// Optional bleed margin in pixels added around all 4 sides via clamped-edge bleed expansion.
    pub bleed_px: f32,
    /// When `true`, expands `/MediaBox` with a print slug margin and draws crisp ISO vector
    /// corner crop marks and 4-edge registration target crosshairs.
    pub crop_marks: bool,
    /// Image stream compression (`Flate` lossless zlib or `Jpeg(quality)` DCTDecode).
    pub compression: PdfCompression,
    /// Optional document title embedded in PDF `/Info` dictionary.
    pub title: Option<String>,
}

impl Default for PdfOptions {
    fn default() -> Self {
        Self {
            dpi: 300.0,
            bleed_px: 0.0,
            crop_marks: false,
            compression: PdfCompression::Flate,
            title: None,
        }
    }
}

/// Descriptor for a single page inside a multi-page PDF 1.7 document.
#[derive(Debug, Clone)]
pub struct PdfPage<'a> {
    pub canvas: &'a Canvas,
    pub options: PdfOptions,
}

/// Encodes a premultiplied RGBA8 `Canvas` into a standalone print-ready PDF 1.7 byte stream.
pub fn encode_pdf(canvas: &Canvas, opts: &PdfOptions) -> Result<Vec<u8>> {
    let page = PdfPage {
        canvas,
        options: opts.clone(),
    };
    encode_multipage_pdf(&[page], opts.title.as_deref())
}

/// Encodes one or more artboard canvases into a standalone multi-page print-ready PDF 1.7 document.
/// Each page carries its own `/MediaBox`, `/BleedBox`, `/TrimBox`, optional full-bleed expansion,
/// and optional ISO vector trim/crop marks & registration crosshairs.
pub fn encode_multipage_pdf(pages: &[PdfPage<'_>], title: Option<&str>) -> Result<Vec<u8>> {
    if pages.is_empty() {
        return Err(VernisError::Codec("Cannot encode 0-page PDF".into()));
    }

    struct EncodedPage {
        img_w: u32,
        img_h: u32,
        media_w: f32,
        media_h: f32,
        bx0: f32,
        by0: f32,
        bx1: f32,
        by1: f32,
        tx0: f32,
        ty0: f32,
        tx1: f32,
        ty1: f32,
        filter_name: &'static str,
        img_stream: Vec<u8>,
        content_bytes: Vec<u8>,
    }

    let mut encoded_pages = Vec::with_capacity(pages.len());
    let mut est_bytes = 2048usize;

    for page in pages {
        let canvas = page.canvas;
        let opts = &page.options;
        if canvas.width == 0 || canvas.height == 0 {
            return Err(VernisError::Codec("Cannot encode 0-sized PDF page".into()));
        }
        let dpi = if opts.dpi.is_finite() && opts.dpi >= 1.0 {
            opts.dpi
        } else {
            300.0
        };
        let pt_per_px = 72.0f32 / dpi;
        let bleed_px_u = if opts.bleed_px.is_finite() && opts.bleed_px > 0.0 {
            (opts.bleed_px.round() as u32).min(1024)
        } else {
            0
        };

        let work_canvas: std::borrow::Cow<'_, Canvas> = if bleed_px_u > 0 {
            std::borrow::Cow::Owned(expand_canvas_bleed(canvas, bleed_px_u))
        } else {
            std::borrow::Cow::Borrowed(canvas)
        };

        let img_w = work_canvas.width;
        let img_h = work_canvas.height;
        let trim_w_pt = canvas.width as f32 * pt_per_px;
        let trim_h_pt = canvas.height as f32 * pt_per_px;
        let bleed_pt = bleed_px_u as f32 * pt_per_px;
        let bleed_w_pt = img_w as f32 * pt_per_px;
        let bleed_h_pt = img_h as f32 * pt_per_px;

        let slug_pt = if opts.crop_marks { 24.0f32 } else { 0.0f32 };
        let media_w = bleed_w_pt + slug_pt * 2.0;
        let media_h = bleed_h_pt + slug_pt * 2.0;

        let bx0 = slug_pt;
        let by0 = slug_pt;
        let bx1 = slug_pt + bleed_w_pt;
        let by1 = slug_pt + bleed_h_pt;

        let tx0 = slug_pt + bleed_pt;
        let ty0 = slug_pt + bleed_pt;
        let tx1 = tx0 + trim_w_pt;
        let ty1 = ty0 + trim_h_pt;

        let (filter_name, img_stream) = match opts.compression {
            PdfCompression::Flate => {
                let rgb = flatten_rgb_over_white(&work_canvas);
                let compressed = miniz_oxide::deflate::compress_to_vec_zlib(&rgb, 4);
                ("/FlateDecode", compressed)
            }
            PdfCompression::Jpeg(q) => {
                let flattened = flatten_canvas_over_white(&work_canvas);
                let jpg = encode_jpeg(&flattened, q.clamp(1, 100))?;
                ("/DCTDecode", jpg)
            }
        };

        let mut content = String::with_capacity(if opts.crop_marks { 2048 } else { 128 });
        let _ = writeln!(
            content,
            "q\n{bleed_w_pt:.4} 0 0 {bleed_h_pt:.4} {bx0:.4} {by0:.4} cm\n/Im0 Do\nQ"
        );
        if opts.crop_marks {
            emit_crop_and_registration_marks(&mut content, tx0, ty0, tx1, ty1, bleed_pt);
        }
        let content_bytes = content.into_bytes();
        est_bytes += img_stream.len() + content_bytes.len() + 512;

        encoded_pages.push(EncodedPage {
            img_w,
            img_h,
            media_w,
            media_h,
            bx0,
            by0,
            bx1,
            by1,
            tx0,
            ty0,
            tx1,
            ty1,
            filter_name,
            img_stream,
            content_bytes,
        });
    }

    let page_count = encoded_pages.len();
    let info_obj_id = 3 + page_count * 3;
    let doc_title = title.unwrap_or("Vernis Studio Print Export");

    // Assemble PDF 1.7 with exact byte-offset xref table
    let mut pdf = Vec::with_capacity(est_bytes);
    pdf.extend_from_slice(b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n");

    let mut offsets: Vec<usize> = Vec::with_capacity(info_obj_id + 1);
    offsets.push(0); // Object 0 (free entry)

    // 1 0 obj: Catalog
    offsets.push(pdf.len());
    pdf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");

    // 2 0 obj: Pages tree
    offsets.push(pdf.len());
    let kids: Vec<String> = (0..page_count)
        .map(|i| format!("{} 0 R", 3 + i * 3))
        .collect();
    let pages_dict = format!(
        "2 0 obj\n<< /Type /Pages /Kids [{}] /Count {page_count} >>\nendobj\n",
        kids.join(" ")
    );
    pdf.extend_from_slice(pages_dict.as_bytes());

    // Emit each page triplet: (Page, Image XObject, Content Stream)
    for (idx, ep) in encoded_pages.iter().enumerate() {
        let page_id = 3 + idx * 3;
        let img_id = page_id + 1;
        let cs_id = page_id + 2;

        offsets.push(pdf.len());
        let page_dict = format!(
            "{page_id} 0 obj\n<< /Type /Page /Parent 2 0 R \
             /MediaBox [0 0 {:.4} {:.4}] \
             /BleedBox [{:.4} {:.4} {:.4} {:.4}] \
             /TrimBox [{:.4} {:.4} {:.4} {:.4}] \
             /Resources << /XObject << /Im0 {img_id} 0 R >> >> \
             /Contents {cs_id} 0 R >>\nendobj\n",
            ep.media_w,
            ep.media_h,
            ep.bx0,
            ep.by0,
            ep.bx1,
            ep.by1,
            ep.tx0,
            ep.ty0,
            ep.tx1,
            ep.ty1
        );
        pdf.extend_from_slice(page_dict.as_bytes());

        offsets.push(pdf.len());
        let img_header = format!(
            "{img_id} 0 obj\n<< /Type /XObject /Subtype /Image /Width {} /Height {} \
             /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter {} /Length {} >>\nstream\n",
            ep.img_w,
            ep.img_h,
            ep.filter_name,
            ep.img_stream.len()
        );
        pdf.extend_from_slice(img_header.as_bytes());
        pdf.extend_from_slice(&ep.img_stream);
        pdf.extend_from_slice(b"\nendstream\nendobj\n");

        offsets.push(pdf.len());
        let cs_header = format!(
            "{cs_id} 0 obj\n<< /Length {} >>\nstream\n",
            ep.content_bytes.len()
        );
        pdf.extend_from_slice(cs_header.as_bytes());
        pdf.extend_from_slice(&ep.content_bytes);
        pdf.extend_from_slice(b"\nendstream\nendobj\n");
    }

    // Info Dictionary
    offsets.push(pdf.len());
    let info = format!(
        "{info_obj_id} 0 obj\n<< /Producer (Vernis {} PDF 1.7 Engine) /Title ({}) >>\nendobj\n",
        crate::VERSION,
        escape_pdf_string(doc_title)
    );
    pdf.extend_from_slice(info.as_bytes());

    // Cross-reference table (exact 20-byte entries per ISO 32000-1)
    let xref_offset = pdf.len();
    let obj_count = offsets.len();
    let mut xref = format!("xref\n0 {obj_count}\n0000000000 65535 f \n");
    for &off in &offsets[1..] {
        let _ = writeln!(xref, "{off:010} 00000 n ");
    }
    pdf.extend_from_slice(xref.as_bytes());

    let trailer = format!(
        "trailer\n<< /Size {obj_count} /Root 1 0 R /Info {info_obj_id} 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n"
    );
    pdf.extend_from_slice(trailer.as_bytes());

    Ok(pdf)
}

/// Emits crisp ISO corner trim/crop marks + 4-edge registration target crosshairs into the PDF content stream.
fn emit_crop_and_registration_marks(
    out: &mut String,
    tx0: f32,
    ty0: f32,
    tx1: f32,
    ty1: f32,
    bleed_pt: f32,
) {
    let gap = bleed_pt.max(5.0);
    let len = 14.0f32;
    let cx = (tx0 + tx1) * 0.5;
    let cy = (ty0 + ty1) * 0.5;
    let reg_off = gap + 7.5;
    let r = 3.8f32;
    let k = r * 0.552_284_8;
    let arm = 6.2f32;

    // Draw two passes: subtle white halo (1.0 pt) underneath crisp black (0.35 pt) for contrast on any slug
    for (width, gray) in [(1.0f32, 1.0f32), (0.35f32, 0.0f32)] {
        let _ = writeln!(out, "q\n{width:.2} w\n{gray:.1} {gray:.1} {gray:.1} RG\n0 J");

        // 8 Corner Crop Marks (BL, BR, TL, TR)
        let lines = [
            // Bottom-left
            (tx0 - gap - len, ty0, tx0 - gap, ty0),
            (tx0, ty0 - gap - len, tx0, ty0 - gap),
            // Bottom-right
            (tx1 + gap, ty0, tx1 + gap + len, ty0),
            (tx1, ty0 - gap - len, tx1, ty0 - gap),
            // Top-left
            (tx0 - gap - len, ty1, tx0 - gap, ty1),
            (tx0, ty1 + gap, tx0, ty1 + gap + len),
            // Top-right
            (tx1 + gap, ty1, tx1 + gap + len, ty1),
            (tx1, ty1 + gap, tx1, ty1 + gap + len),
        ];
        for (x0, y0, x1, y1) in lines {
            let _ = writeln!(out, "{x0:.3} {y0:.3} m {x1:.3} {y1:.3} l S");
        }

        // 4 Registration Target Crosshairs (Top, Bottom, Left, Right midpoints)
        let centers = [
            (cx, ty1 + reg_off),
            (cx, ty0 - reg_off),
            (tx0 - reg_off, cy),
            (tx1 + reg_off, cy),
        ];
        for (rx, ry) in centers {
            // Crosshairs
            let _ = writeln!(
                out,
                "{:.3} {:.3} m {:.3} {:.3} l {:.3} {:.3} m {:.3} {:.3} l S",
                rx - arm,
                ry,
                rx + arm,
                ry,
                rx,
                ry - arm,
                rx,
                ry + arm
            );
            // Circle via 4 cubic Bézier segments
            let _ = writeln!(
                out,
                "{:.3} {:.3} m \
                 {:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c \
                 {:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c \
                 {:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c \
                 {:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c S",
                rx + r,
                ry,
                rx + r,
                ry + k,
                rx + k,
                ry + r,
                rx,
                ry + r,
                rx - k,
                ry + r,
                rx - r,
                ry + k,
                rx - r,
                ry,
                rx - r,
                ry - k,
                rx - k,
                ry - r,
                rx,
                ry - r,
                rx + k,
                ry - r,
                rx + r,
                ry - k,
                rx + r,
                ry
            );
        }
        out.push_str("Q\n");
    }
}

/// Expands a `Canvas` by `bleed` pixels on all 4 sides using clamped-edge bleed replication.
fn expand_canvas_bleed(src: &Canvas, bleed: u32) -> Canvas {
    let nw = src.width + bleed * 2;
    let nh = src.height + bleed * 2;
    let mut out = Canvas::new(nw, nh);
    let sw = src.width as usize;
    let sh = src.height as usize;
    let b = bleed as usize;

    out.parallel_rows_mut(|y, row| {
        let sy = (y as usize).saturating_sub(b).min(sh - 1);
        let src_row = &src.data[sy * sw * 4..(sy + 1) * sw * 4];
        for x in 0..nw as usize {
            let sx = x.saturating_sub(b).min(sw - 1);
            row[x * 4..x * 4 + 4].copy_from_slice(&src_row[sx * 4..sx * 4 + 4]);
        }
    });
    out
}

/// Flattens premultiplied RGBA8 pixels over white paper `(255, 255, 255)` into tightly packed RGB24.
fn flatten_rgb_over_white(canvas: &Canvas) -> Vec<u8> {
    let pixels = (canvas.width as usize) * (canvas.height as usize);
    let mut rgb = Vec::with_capacity(pixels * 3);
    for px in canvas.data.chunks_exact(4) {
        let a = px[3] as u32;
        if a == 255 {
            rgb.push(px[0]);
            rgb.push(px[1]);
            rgb.push(px[2]);
        } else {
            let inv = 255 - a;
            rgb.push((px[0] as u32 + inv).min(255) as u8);
            rgb.push((px[1] as u32 + inv).min(255) as u8);
            rgb.push((px[2] as u32 + inv).min(255) as u8);
        }
    }
    rgb
}

fn flatten_canvas_over_white(canvas: &Canvas) -> Canvas {
    let mut out = Canvas::new(canvas.width, canvas.height);
    for (dst, src) in out.data.chunks_exact_mut(4).zip(canvas.data.chunks_exact(4)) {
        let a = src[3] as u32;
        if a == 255 {
            dst.copy_from_slice(src);
        } else {
            let inv = 255 - a;
            dst[0] = (src[0] as u32 + inv).min(255) as u8;
            dst[1] = (src[1] as u32 + inv).min(255) as u8;
            dst[2] = (src[2] as u32 + inv).min(255) as u8;
            dst[3] = 255;
        }
    }
    out
}

fn escape_pdf_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            c if c.is_ascii() && !c.is_ascii_control() => out.push(c),
            _ => out.push(' '),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::Color;

    #[test]
    fn test_pdf_flate_and_crop_marks_structure() {
        let c = Canvas::filled(300, 400, Color::from_rgb8(18, 36, 72));
        let bytes = encode_pdf(
            &c,
            &PdfOptions {
                dpi: 300.0,
                bleed_px: 36.0,
                crop_marks: true,
                compression: PdfCompression::Flate,
                title: Some("Print Test (A4)".into()),
            },
        )
        .unwrap();

        assert!(bytes.starts_with(b"%PDF-1.7\n"));
        let txt = String::from_utf8_lossy(&bytes);
        assert!(txt.contains("/Filter /FlateDecode"));
        assert!(txt.contains("/Width 372 /Height 472")); // 300+72 x 400+72
        assert!(txt.contains("/MediaBox [0 0 "));
        assert!(txt.contains("/BleedBox ["));
        assert!(txt.contains("/TrimBox ["));
        assert!(txt.contains(" m ") && txt.contains(" l S") && txt.contains(" c S"));
        assert!(txt.contains("xref\n0 7\n"));
        assert!(txt.ends_with("%%EOF\n"));

        // Verify startxref points directly to `xref\n` in raw PDF bytes
        let sx_marker = b"startxref\n";
        let sx_pos = bytes
            .windows(sx_marker.len())
            .rposition(|w| w == sx_marker)
            .unwrap();
        let tail_ascii = std::str::from_utf8(&bytes[sx_pos + sx_marker.len()..]).unwrap();
        let xref_off: usize = tail_ascii.lines().next().unwrap().trim().parse().unwrap();
        assert_eq!(&bytes[xref_off..xref_off + 5], b"xref\n");

        // Verify each xref object offset points directly to `<id> 0 obj` in raw PDF bytes
        let xref_ascii = std::str::from_utf8(&bytes[xref_off..sx_pos]).unwrap();
        assert!(xref_ascii.contains("trailer\n"));
        for (idx, line) in xref_ascii.lines().skip(3).take(6).enumerate() {
            let obj_num = idx + 1;
            let obj_off: usize = line[..10].parse().unwrap();
            let expected = format!("{obj_num} 0 obj");
            assert_eq!(
                &bytes[obj_off..obj_off + expected.len()],
                expected.as_bytes(),
                "xref offset mismatch for object {obj_num}"
            );
        }
    }

    #[test]
    fn test_pdf_jpeg_dct_compression() {
        let c = Canvas::filled(120, 80, Color::from_rgb8(210, 95, 40));
        let bytes = encode_pdf(
            &c,
            &PdfOptions {
                dpi: 150.0,
                bleed_px: 0.0,
                crop_marks: false,
                compression: PdfCompression::Jpeg(90),
                title: None,
            },
        )
        .unwrap();
        assert!(bytes.starts_with(b"%PDF-1.7\n"));
        let txt = String::from_utf8_lossy(&bytes);
        assert!(txt.contains("/Filter /DCTDecode"));
        assert!(txt.ends_with("%%EOF\n"));
    }

    #[test]
    fn test_multipage_pdf_17_independent_boxes_and_xref() {
        let p1 = Canvas::filled(200, 100, Color::from_rgb8(12, 24, 48));
        let p2 = Canvas::filled(150, 240, Color::from_rgb8(48, 12, 36));
        let p3 = Canvas::filled(180, 180, Color::from_rgb8(12, 48, 32));
        let pages = [
            PdfPage {
                canvas: &p1,
                options: PdfOptions {
                    dpi: 300.0,
                    bleed_px: 12.0,
                    crop_marks: true,
                    compression: PdfCompression::Flate,
                    title: None,
                },
            },
            PdfPage {
                canvas: &p2,
                options: PdfOptions {
                    dpi: 300.0,
                    bleed_px: 0.0,
                    crop_marks: false,
                    compression: PdfCompression::Jpeg(88),
                    title: None,
                },
            },
            PdfPage {
                canvas: &p3,
                options: PdfOptions {
                    dpi: 150.0,
                    bleed_px: 8.0,
                    crop_marks: true,
                    compression: PdfCompression::Flate,
                    title: None,
                },
            },
        ];

        assert!(encode_multipage_pdf(&[], None).is_err());

        let bytes = encode_multipage_pdf(&pages, Some("Campaign Book")).unwrap();
        assert!(bytes.starts_with(b"%PDF-1.7\n"));
        let txt = String::from_utf8_lossy(&bytes);
        assert!(txt.contains("/Kids [3 0 R 6 0 R 9 0 R] /Count 3"));
        assert_eq!(txt.matches("/Type /Page ").count(), 3);
        assert!(txt.contains("xref\n0 13\n"));
        assert!(txt.ends_with("%%EOF\n"));

        // Verify byte-exact xref offsets for all 12 objects (1..=12)
        let sx_marker = b"startxref\n";
        let sx_pos = bytes
            .windows(sx_marker.len())
            .rposition(|w| w == sx_marker)
            .unwrap();
        let tail_ascii = std::str::from_utf8(&bytes[sx_pos + sx_marker.len()..]).unwrap();
        let xref_off: usize = tail_ascii.lines().next().unwrap().trim().parse().unwrap();
        let xref_ascii = std::str::from_utf8(&bytes[xref_off..sx_pos]).unwrap();
        for (idx, line) in xref_ascii.lines().skip(3).take(12).enumerate() {
            let obj_num = idx + 1;
            let obj_off: usize = line[..10].parse().unwrap();
            let expected = format!("{obj_num} 0 obj");
            assert_eq!(
                &bytes[obj_off..obj_off + expected.len()],
                expected.as_bytes(),
                "multi-page xref mismatch for obj {obj_num}"
            );
        }
    }
}
