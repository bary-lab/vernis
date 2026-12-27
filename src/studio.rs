//! Zero-dependency live hot-reload browser Studio IDE (`vernis studio <file.vrn> [--port 4174]`).
//! Powered purely by `std::net::TcpListener` with a split-pane `.vrn` live editor, automatic
//! disk-change hot reload, zoom/pan canvas stage, real-time WCAG `eval` score & debug overlay,
//! 1-click `Autofix`, and 1-click PNG / WebP / SVG / Print-PDF export.

use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

use crate::codec::pdf::{encode_pdf, PdfOptions};
use crate::codec::svg_export::export_svg;
use crate::codec::{encode_canvas, ImageFormat};
use crate::dsl::json::JsonValue;
use crate::dsl::parse_scene;
use crate::error::{Result, VernisError};
use crate::eval::{autofix_scene, evaluate_scene, render_debug_overlay, AuditReport};
use crate::font::FontRegistry;
use crate::scene::{render_scene, Scene};

#[derive(Debug, Clone)]
pub struct StudioConfig {
    pub file: PathBuf,
    pub host: String,
    pub port: u16,
}

impl StudioConfig {
    pub fn new(file: PathBuf, port: u16) -> Self {
        Self {
            file,
            host: "127.0.0.1".to_string(),
            port,
        }
    }
}

struct StudioState {
    file_path: PathBuf,
    base_dir: PathBuf,
    source: String,
    disk_mtime: Option<SystemTime>,
    revision: u64,
    active_scene: Option<Scene>,
    preview_png: Vec<u8>,
    debug_png: Vec<u8>,
    last_report: Option<AuditReport>,
    last_render_ms: f64,
    last_error: Option<String>,
    fonts: Arc<FontRegistry>,
}

impl StudioState {
    fn new(file_path: PathBuf, fonts: Arc<FontRegistry>) -> Result<Self> {
        let source = std::fs::read_to_string(&file_path)?;
        let disk_mtime = std::fs::metadata(&file_path)
            .and_then(|m| m.modified())
            .ok();
        let base_dir = file_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();

        let mut st = Self {
            file_path,
            base_dir,
            source,
            disk_mtime,
            revision: 1,
            active_scene: None,
            preview_png: Vec::new(),
            debug_png: Vec::new(),
            last_report: None,
            last_render_ms: 0.0,
            last_error: None,
            fonts,
        };
        st.recompile_current();
        Ok(st)
    }

    fn sync_from_disk(&mut self) -> bool {
        let Ok(mtime) = std::fs::metadata(&self.file_path).and_then(|m| m.modified()) else {
            return false;
        };
        if self.disk_mtime != Some(mtime)
            && let Ok(disk_src) = std::fs::read_to_string(&self.file_path)
        {
            self.disk_mtime = Some(mtime);
            if disk_src != self.source {
                self.source = disk_src;
                self.revision += 1;
                self.recompile_current();
                return true;
            }
        }
        false
    }

    fn recompile_current(&mut self) {
        let t0 = Instant::now();
        match parse_scene(&self.source, &HashMap::new(), &self.base_dir) {
            Ok(scene) => match evaluate_scene(&scene, &self.fonts) {
                Ok((report, out)) => {
                    let dbg = render_debug_overlay(&out.canvas, &report);
                    self.preview_png = encode_canvas(&out.canvas, ImageFormat::Png, 92)
                        .unwrap_or_default();
                    self.debug_png =
                        encode_canvas(&dbg, ImageFormat::Png, 92).unwrap_or_default();
                    self.active_scene = Some(scene);
                    self.last_report = Some(report);
                    self.last_render_ms = t0.elapsed().as_secs_f64() * 1000.0;
                    self.last_error = None;
                }
                Err(e) => {
                    self.last_error = Some(e.to_string());
                }
            },
            Err(e) => {
                self.last_error = Some(e.to_string());
            }
        }
    }

    fn state_json(&self) -> JsonValue {
        let mut m = BTreeMap::new();
        m.insert("revision".into(), JsonValue::Number(self.revision as f64));
        m.insert(
            "file".into(),
            JsonValue::String(
                self.file_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("scene.vrn")
                    .to_string(),
            ),
        );
        m.insert("source".into(), JsonValue::String(self.source.clone()));
        m.insert(
            "render_ms".into(),
            JsonValue::Number(((self.last_render_ms * 10.0).round()) / 10.0),
        );
        if let Some(sc) = &self.active_scene {
            m.insert("width".into(), JsonValue::Number(sc.width as f64));
            m.insert("height".into(), JsonValue::Number(sc.height as f64));
        }
        if let Some(rep) = &self.last_report {
            m.insert("eval".into(), rep.to_json());
        } else {
            m.insert("eval".into(), JsonValue::Null);
        }
        if let Some(err) = &self.last_error {
            m.insert("error".into(), JsonValue::String(err.clone()));
        } else {
            m.insert("error".into(), JsonValue::Null);
        }
        JsonValue::Object(m)
    }
}

/// Handle to a running background `vernis studio` HTTP server (ideal for CLI & integration tests).
pub struct StudioHandle {
    pub addr: SocketAddr,
    shutdown: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl StudioHandle {
    pub fn url(&self) -> String {
        format!("http://{}", self.addr)
    }

    pub fn shutdown(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for StudioHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Starts the live hot-reload Studio HTTP server on a background thread (supports `port: 0`).
pub fn start_studio_server(cfg: &StudioConfig, fonts: Arc<FontRegistry>) -> Result<StudioHandle> {
    let state = Arc::new(Mutex::new(StudioState::new(cfg.file.clone(), fonts)?));
    let bind_addr = format!("{}:{}", cfg.host, cfg.port);
    let listener = TcpListener::bind(&bind_addr)
        .map_err(|e| VernisError::Cli(format!("Failed to bind studio on {bind_addr}: {e}")))?;
    let addr = listener.local_addr()?;
    listener.set_nonblocking(true)?;

    let shutdown = Arc::new(AtomicBool::new(false));
    let shut_clone = Arc::clone(&shutdown);
    let state_clone = Arc::clone(&state);

    let thread = thread::spawn(move || {
        while !shut_clone.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
                    handle_connection(&mut stream, &state_clone);
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(12));
                }
                Err(_) => {
                    thread::sleep(Duration::from_millis(25));
                }
            }
        }
    });

    Ok(StudioHandle {
        addr,
        shutdown,
        thread: Some(thread),
    })
}

/// Runs the blocking CLI `vernis studio` loop until interrupted.
pub fn run_studio_blocking(cfg: &StudioConfig) -> Result<()> {
    let fonts = Arc::new(FontRegistry::new_system());
    let handle = start_studio_server(cfg, fonts)?;
    println!(
        "Vernis {} Studio running at {} (watching {})",
        crate::VERSION,
        handle.url(),
        cfg.file.display()
    );
    println!("Press Ctrl-C to stop.");
    loop {
        thread::sleep(Duration::from_secs(1));
    }
}

struct HttpRequest {
    method: String,
    path: String,
    query: HashMap<String, String>,
    body: Vec<u8>,
}

fn read_http_request(stream: &mut TcpStream) -> Option<HttpRequest> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let header_end;

    loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = find_subslice(&buf, b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
        if buf.len() > 65_536 {
            return None;
        }
    }

    let head_str = std::str::from_utf8(&buf[..header_end]).ok()?;
    let mut lines = head_str.split("\r\n");
    let req_line = lines.next()?;
    let mut parts = req_line.split_whitespace();
    let method = parts.next()?.to_ascii_uppercase();
    let target = parts.next()?;

    let mut content_len = 0usize;
    for line in lines {
        if let Some((k, v)) = line.split_once(':')
            && k.trim().eq_ignore_ascii_case("content-length")
        {
            content_len = v.trim().parse::<usize>().unwrap_or(0).min(4 * 1024 * 1024);
        }
    }

    let mut body = buf[header_end..].to_vec();
    while body.len() < content_len {
        let need = (content_len - body.len()).min(chunk.len());
        let n = stream.read(&mut chunk[..need]).ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(content_len);

    let (path, query_str) = match target.split_once('?') {
        Some((p, q)) => (p.to_string(), q),
        None => (target.to_string(), ""),
    };
    let mut query = HashMap::new();
    for pair in query_str.split('&').filter(|s| !s.is_empty()) {
        if let Some((k, v)) = pair.split_once('=') {
            query.insert(k.to_string(), v.to_string());
        } else {
            query.insert(pair.to_string(), "1".to_string());
        }
    }

    Some(HttpRequest {
        method,
        path,
        query,
        body,
    })
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn send_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: &str,
    extra_headers: &str,
    body: &[u8],
) {
    let head = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         Connection: close\r\n\
         {extra_headers}\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn handle_connection(stream: &mut TcpStream, state: &Arc<Mutex<StudioState>>) {
    let Some(req) = read_http_request(stream) else {
        return;
    };

    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/") => {
            send_response(
                stream,
                "200 OK",
                "text/html; charset=utf-8",
                "",
                STUDIO_HTML.as_bytes(),
            );
        }
        ("GET", "/api/poll") => {
            let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
            let changed = st.sync_from_disk();
            let mut m = BTreeMap::new();
            m.insert("revision".into(), JsonValue::Number(st.revision as f64));
            m.insert("disk_changed".into(), JsonValue::Bool(changed));
            let payload = JsonValue::Object(m).to_compact_string();
            send_response(
                stream,
                "200 OK",
                "application/json; charset=utf-8",
                "",
                payload.as_bytes(),
            );
        }
        ("GET", "/api/state") => {
            let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
            st.sync_from_disk();
            let payload = st.state_json().to_compact_string();
            send_response(
                stream,
                "200 OK",
                "application/json; charset=utf-8",
                "",
                payload.as_bytes(),
            );
        }
        ("POST", "/api/render") => {
            let save = req.query.get("save").is_some_and(|v| v == "1" || v == "true");
            let new_src = match String::from_utf8(req.body) {
                Ok(s) => s,
                Err(_) => {
                    send_response(
                        stream,
                        "400 Bad Request",
                        "application/json; charset=utf-8",
                        "",
                        br#"{"error":"Invalid UTF-8 body"}"#,
                    );
                    return;
                }
            };
            let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
            st.source = new_src;
            st.revision += 1;
            if save && std::fs::write(&st.file_path, &st.source).is_ok() {
                st.disk_mtime = std::fs::metadata(&st.file_path)
                    .and_then(|m| m.modified())
                    .ok();
            }
            st.recompile_current();
            let payload = st.state_json().to_compact_string();
            send_response(
                stream,
                "200 OK",
                "application/json; charset=utf-8",
                "",
                payload.as_bytes(),
            );
        }
        ("POST", "/api/autofix") => {
            let mut st = state.lock().unwrap_or_else(|e| e.into_inner());
            let Some(scene) = st.active_scene.clone() else {
                send_response(
                    stream,
                    "400 Bad Request",
                    "application/json; charset=utf-8",
                    "",
                    br#"{"error":"No valid parsed scene to autofix"}"#,
                );
                return;
            };
            match autofix_scene(&scene, &st.fonts) {
                Ok(res) => {
                    let dbg = render_debug_overlay(&res.rendered.canvas, &res.after);
                    st.preview_png = encode_canvas(&res.rendered.canvas, ImageFormat::Png, 92)
                        .unwrap_or_default();
                    st.debug_png =
                        encode_canvas(&dbg, ImageFormat::Png, 92).unwrap_or_default();
                    st.active_scene = Some(res.fixed_scene);
                    st.last_report = Some(res.after.clone());
                    st.last_error = None;
                    st.revision += 1;

                    let mut m = BTreeMap::new();
                    m.insert("revision".into(), JsonValue::Number(st.revision as f64));
                    m.insert("before".into(), res.before.to_json());
                    m.insert("after".into(), res.after.to_json());
                    m.insert(
                        "actions".into(),
                        JsonValue::Array(
                            res.actions
                                .iter()
                                .map(|a| {
                                    JsonValue::String(format!(
                                        "[pass {}] #{}: {}",
                                        a.pass, a.node_id, a.action
                                    ))
                                })
                                .collect(),
                        ),
                    );
                    let payload = JsonValue::Object(m).to_compact_string();
                    send_response(
                        stream,
                        "200 OK",
                        "application/json; charset=utf-8",
                        "",
                        payload.as_bytes(),
                    );
                }
                Err(e) => {
                    let mut m = BTreeMap::new();
                    m.insert("error".into(), JsonValue::String(e.to_string()));
                    let payload = JsonValue::Object(m).to_compact_string();
                    send_response(
                        stream,
                        "500 Internal Server Error",
                        "application/json; charset=utf-8",
                        "",
                        payload.as_bytes(),
                    );
                }
            }
        }
        ("GET", "/api/preview.png") => {
            let debug = req.query.get("debug").is_some_and(|v| v == "1" || v == "true");
            let scale = req
                .query
                .get("scale")
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(1.0);
            let st = state.lock().unwrap_or_else(|e| e.into_inner());
            if (scale - 1.0).abs() > 0.01
                && !debug
                && let Some(scene) = &st.active_scene
                && let Ok(scaled) = scene.scaled(scale)
                && let Ok(out) = render_scene(&scaled, &st.fonts)
                && let Ok(png) = encode_canvas(&out.canvas, ImageFormat::Png, 92)
            {
                send_response(stream, "200 OK", "image/png", "", &png);
                return;
            }
            let bytes = if debug {
                &st.debug_png
            } else {
                &st.preview_png
            };
            if bytes.is_empty() {
                send_response(stream, "404 Not Found", "text/plain", "", b"No preview");
            } else {
                send_response(stream, "200 OK", "image/png", "", bytes);
            }
        }
        ("GET", "/api/export") => {
            let fmt_str = req
                .query
                .get("format")
                .map(String::as_str)
                .unwrap_or("png")
                .to_ascii_lowercase();
            let scale = req
                .query
                .get("scale")
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(1.0);
            let bleed = req
                .query
                .get("bleed")
                .and_then(|v| v.parse::<f32>().ok())
                .unwrap_or(0.0);
            let crop_marks = req
                .query
                .get("crop_marks")
                .is_some_and(|v| v == "1" || v == "true");

            let st = state.lock().unwrap_or_else(|e| e.into_inner());
            let Some(scene) = &st.active_scene else {
                send_response(
                    stream,
                    "400 Bad Request",
                    "text/plain",
                    "",
                    b"No valid scene to export",
                );
                return;
            };
            let stem = st
                .file_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("vernis_export");

            let scaled = match scene.scaled(scale) {
                Ok(s) => s,
                Err(e) => {
                    send_response(
                        stream,
                        "400 Bad Request",
                        "text/plain",
                        "",
                        e.to_string().as_bytes(),
                    );
                    return;
                }
            };

            match fmt_str.as_str() {
                "svg" => {
                    let svg = export_svg(&scaled, &st.fonts);
                    let hdr = format!(
                        "Content-Disposition: attachment; filename=\"{stem}.svg\"\r\n"
                    );
                    send_response(
                        stream,
                        "200 OK",
                        "image/svg+xml; charset=utf-8",
                        &hdr,
                        svg.as_bytes(),
                    );
                }
                "pdf" => match render_scene(&scaled, &st.fonts).and_then(|out| {
                    encode_pdf(
                        &out.canvas,
                        &PdfOptions {
                            dpi: 300.0,
                            bleed_px: bleed,
                            crop_marks,
                            title: Some(stem.to_string()),
                            ..Default::default()
                        },
                    )
                }) {
                    Ok(pdf) => {
                        let hdr = format!(
                            "Content-Disposition: attachment; filename=\"{stem}.pdf\"\r\n"
                        );
                        send_response(stream, "200 OK", "application/pdf", &hdr, &pdf);
                    }
                    Err(e) => send_response(
                        stream,
                        "500 Internal Server Error",
                        "text/plain",
                        "",
                        e.to_string().as_bytes(),
                    ),
                },
                "webp" | "jpg" | "jpeg" | "png" => {
                    let (fmt, mime, ext) = match fmt_str.as_str() {
                        "webp" => (ImageFormat::Webp, "image/webp", "webp"),
                        "jpg" | "jpeg" => (ImageFormat::Jpeg, "image/jpeg", "jpg"),
                        _ => (ImageFormat::Png, "image/png", "png"),
                    };
                    match render_scene(&scaled, &st.fonts)
                        .and_then(|out| encode_canvas(&out.canvas, fmt, 92))
                    {
                        Ok(bytes) => {
                            let hdr = format!(
                                "Content-Disposition: attachment; filename=\"{stem}.{ext}\"\r\n"
                            );
                            send_response(stream, "200 OK", mime, &hdr, &bytes);
                        }
                        Err(e) => send_response(
                            stream,
                            "500 Internal Server Error",
                            "text/plain",
                            "",
                            e.to_string().as_bytes(),
                        ),
                    }
                }
                _ => send_response(
                    stream,
                    "400 Bad Request",
                    "text/plain",
                    "",
                    b"Unsupported export format",
                ),
            }
        }
        _ => {
            send_response(stream, "404 Not Found", "text/plain", "", b"Not Found");
        }
    }
}

const STUDIO_HTML: &str = r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8"/>
<meta name="viewport" content="width=device-width,initial-scale=1"/>
<title>Vernis Studio — Live .vrn Design IDE</title>
<style>
:root{--bg:#060912;--panel:#0d1323;--border:#1e293b;--fg:#f8fafc;--muted:#94a3b8;--accent:#38bdf8;--ok:#34d399;--warn:#fbbf24;--err:#f87171}
*{box-sizing:border-box;margin:0;padding:0}
body{background:var(--bg);color:var(--fg);font:13px/1.45 -apple-system,BlinkMacSystemFont,"Segoe UI",Roboto,sans-serif;height:100vh;display:flex;flex-direction:column;overflow:hidden}
header{height:48px;background:var(--panel);border-bottom:1px solid var(--border);display:flex;align-items:center;justify-content:space-between;padding:0 14px;gap:10px}
.brand{display:flex;align-items:center;gap:10px;font-weight:700;letter-spacing:.3px}
.logo{width:24px;height:24px;border-radius:7px;background:linear-gradient(135deg,#38bdf8,#6366f1,#ec4899);display:grid;place-items:center;font-size:13px;color:#fff}
.pill{background:#162036;border:1px solid var(--border);border-radius:999px;padding:3px 10px;color:var(--muted);font:11px/1.3 ui-monospace,SFMono-Regular,Menlo,monospace}
.badge{padding:4px 10px;border-radius:999px;font:700 11px/1.2 ui-monospace,monospace;border:1px solid transparent;cursor:pointer}
.badge.ok{background:rgba(16,185,129,.18);color:var(--ok);border-color:rgba(52,211,153,.45)}
.badge.fail{background:rgba(248,113,113,.18);color:var(--err);border-color:rgba(248,113,113,.45)}
.toolbar{display:flex;align-items:center;gap:6px;flex-wrap:wrap}
button,select{background:#162036;color:var(--fg);border:1px solid var(--border);border-radius:7px;padding:5px 10px;font:600 12px/1.2 inherit;cursor:pointer}
button:hover,select:hover{border-color:#38bdf8}
button.primary{background:linear-gradient(135deg,#0284c7,#6366f1);border-color:rgba(255,255,255,.25)}
button.active{background:rgba(56,189,248,.22);border-color:var(--accent);color:#bae6fd}
main{flex:1;display:grid;grid-template-columns:minmax(340px,42%) 1fr;min-height:0}
.editor-pane{display:flex;flex-direction:column;border-right:1px solid var(--border);background:#090e1c;min-height:0}
.pane-bar{height:34px;padding:0 12px;border-bottom:1px solid var(--border);display:flex;align-items:center;justify-content:space-between;color:var(--muted);font-size:11px}
textarea{flex:1;width:100%;resize:none;border:0;outline:0;background:#090e1c;color:#e2e8f0;padding:14px;font:12.5px/1.55 ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;tab-size:2}
.err-bar{display:none;background:rgba(239,68,68,.16);color:#fecaca;border-top:1px solid rgba(248,113,113,.45);padding:8px 12px;font:12px/1.4 ui-monospace,monospace;max-height:110px;overflow:auto}
.stage-pane{position:relative;display:flex;flex-direction:column;background:radial-gradient(circle at 50% 45%,#111932,#060912);min-height:0;overflow:hidden}
.stage{flex:1;position:relative;overflow:hidden;cursor:grab;user-select:none;display:grid;place-items:center}
.stage.dragging{cursor:grabbing}
.stage img{transform-origin:center center;box-shadow:0 24px 70px rgba(0,0,0,.72);border:1px solid rgba(255,255,255,.14);border-radius:4px;max-width:none;pointer-events:none}
.issues{position:absolute;right:14px;top:44px;width:340px;max-height:55vh;overflow:auto;background:rgba(13,19,35,.96);border:1px solid var(--border);border-radius:10px;padding:12px;display:none;z-index:10;box-shadow:0 20px 50px rgba(0,0,0,.6)}
.issues h4{font-size:12px;margin-bottom:8px;color:#cbd5e1}
.issue-item{font-size:11.5px;padding:6px 8px;border-radius:6px;background:rgba(248,113,113,.12);border:1px solid rgba(248,113,113,.28);margin-bottom:6px;color:#fecaca}
</style>
</head>
<body>
<header>
  <div class="brand">
    <div class="logo">V</div>
    <span>Vernis Studio</span>
    <span id="filePill" class="pill">loading...</span>
    <span id="dimPill" class="pill">—</span>
    <button id="evalBadge" class="badge ok" title="Click to toggle WCAG audit issues">EVAL —</button>
  </div>
  <div class="toolbar">
    <button id="autofixBtn" class="primary">Autofix</button>
    <button id="debugBtn">Audit Overlay</button>
    <select id="scaleSel" title="Export / Retina Scale">
      <option value="1">1× Standard</option>
      <option value="2">2× Retina</option>
      <option value="3">3× Ultra</option>
    </select>
    <button onclick="download('png')">PNG</button>
    <button onclick="download('webp')">WebP</button>
    <button onclick="download('svg')">SVG</button>
    <button onclick="download('pdf')">PDF</button>
    <button onclick="download('pdf',true)" title="300 DPI PDF with 36px bleed & ISO crop marks">Print PDF</button>
  </div>
</header>
<main>
  <section class="editor-pane">
    <div class="pane-bar">
      <span id="statusTxt">Hot-reload active · Cmd/Ctrl+S saves to disk</span>
      <button id="saveBtn">Save &amp; Render</button>
    </div>
    <textarea id="editor" spellcheck="false"></textarea>
    <div id="errBar" class="err-bar"></div>
  </section>
  <section class="stage-pane">
    <div class="pane-bar">
      <span id="zoomTxt">Zoom: Fit</span>
      <div class="toolbar">
        <button onclick="zoomBy(0.85)">−</button>
        <button onclick="fitView()">Fit</button>
        <button onclick="setZoom(1)">100%</button>
        <button onclick="zoomBy(1.18)">+</button>
      </div>
    </div>
    <div id="stage" class="stage"><img id="preview" alt="Vernis live preview"/></div>
    <div id="issuesPanel" class="issues"></div>
  </section>
</main>
<script>
const ed=document.getElementById('editor'),img=document.getElementById('preview'),stage=document.getElementById('stage');
const errBar=document.getElementById('errBar'),evalBadge=document.getElementById('evalBadge'),issuesPanel=document.getElementById('issuesPanel');
const filePill=document.getElementById('filePill'),dimPill=document.getElementById('dimPill'),statusTxt=document.getElementById('statusTxt');
const zoomTxt=document.getElementById('zoomTxt'),debugBtn=document.getElementById('debugBtn'),scaleSel=document.getElementById('scaleSel');
let rev=0,debugMode=false,scale=1,tx=0,ty=0,dragging=false,dx=0,dy=0,debounce=null,naturalW=0,naturalH=0;

function applyTransform(){img.style.transform=`translate(${tx}px,${ty}px) scale(${scale})`;zoomTxt.textContent=`Zoom: ${Math.round(scale*100)}%`;}
function setZoom(z){scale=Math.max(0.1,Math.min(8,z));applyTransform();}
function zoomBy(f){setZoom(scale*f);}
function fitView(){if(!naturalW||!naturalH)return;const r=stage.getBoundingClientRect();scale=Math.min((r.width-48)/naturalW,(r.height-48)/naturalH,1);tx=0;ty=0;applyTransform();}
stage.addEventListener('wheel',e=>{e.preventDefault();zoomBy(e.deltaY<0?1.12:0.89);},{passive:false});
stage.addEventListener('mousedown',e=>{dragging=true;dx=e.clientX-tx;dy=e.clientY-ty;stage.classList.add('dragging');});
window.addEventListener('mouseup',()=>{dragging=false;stage.classList.remove('dragging');});
window.addEventListener('mousemove',e=>{if(!dragging)return;tx=e.clientX-dx;ty=e.clientY-dy;applyTransform();});

function refreshImg(){img.src=`/api/preview.png?rev=${rev}&debug=${debugMode?1:0}`;}
img.onload=()=>{const first=!naturalW;naturalW=img.naturalWidth;naturalH=img.naturalHeight;if(first)fitView();};

function updateUi(data,syncEditor){
  rev=data.revision||rev;
  if(data.file)filePill.textContent=data.file;
  if(data.width&&data.height)dimPill.textContent=`${data.width}×${data.height}`;
  if(syncEditor&&typeof data.source==='string'&&ed.value!==data.source)ed.value=data.source;
  if(data.error){errBar.style.display='block';errBar.textContent=data.error;}else{errBar.style.display='none';}
  if(data.eval){
    const s=data.eval.score,ok=data.eval.passed;
    evalBadge.textContent=`EVAL ${s}/100 ${ok?'PASS':'FAIL'}`;
    evalBadge.className='badge '+(ok?'ok':'fail');
    const issues=data.eval.issues||[];
    issuesPanel.innerHTML=issues.length
      ?`<h4>Visual Audit Issues (${issues.length})</h4>`+issues.map(i=>`<div class="issue-item">[${i.severity}] ${i.message}</div>`).join('')
      :`<h4>Visual Audit</h4><div style="color:#34d399">100% clean — zero WCAG, truncation, overlap, or OOB issues.</div>`;
  }
  if(typeof data.render_ms==='number')statusTxt.textContent=`Rendered in ${data.render_ms.toFixed(1)} ms · rev #${rev}`;
  refreshImg();
}

async function loadState(syncEditor){const r=await fetch('/api/state');updateUi(await r.json(),syncEditor);}
async function pushRender(save){
  const r=await fetch(`/api/render?save=${save?1:0}`,{method:'POST',body:ed.value});
  updateUi(await r.json(),false);
}
ed.addEventListener('input',()=>{clearTimeout(debounce);debounce=setTimeout(()=>pushRender(false),280);});
ed.addEventListener('keydown',e=>{
  if((e.metaKey||e.ctrlKey)&&e.key.toLowerCase()==='s'){e.preventDefault();pushRender(true);}
  if(e.key==='Tab'){e.preventDefault();const s=ed.selectionStart;ed.value=ed.value.slice(0,s)+'  '+ed.value.slice(ed.selectionEnd);ed.selectionStart=ed.selectionEnd=s+2;}
});
document.getElementById('saveBtn').onclick=()=>pushRender(true);
debugBtn.onclick=()=>{debugMode=!debugMode;debugBtn.classList.toggle('active',debugMode);refreshImg();};
evalBadge.onclick=()=>{issuesPanel.style.display=issuesPanel.style.display==='block'?'none':'block';};
document.getElementById('autofixBtn').onclick=async()=>{
  statusTxt.textContent='Running autonomous WCAG & layout autofix...';
  const r=await fetch('/api/autofix',{method:'POST'});const d=await r.json();
  if(d.after){updateUi({revision:d.revision,eval:d.after,error:null},false);statusTxt.textContent=`Autofix: ${d.before.score} → ${d.after.score}/100 (${(d.actions||[]).length} actions)`;}
};
function download(fmt,print){
  const sc=scaleSel.value||'1';
  const extra=print?'&bleed=36&crop_marks=1':'';
  window.location.href=`/api/export?format=${fmt}&scale=${sc}${extra}`;
}
setInterval(async()=>{try{const r=await fetch('/api/poll');const d=await r.json();if(d.disk_changed)loadState(true);}catch(_){}},800);
loadState(true);
</script>
</body>
</html>
"##;
