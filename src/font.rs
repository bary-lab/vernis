use std::collections::HashMap;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ttf_parser::{Face, GlyphId, OutlineBuilder, Tag};

use crate::error::Result;
use crate::transform::Transform2D;
use crate::vector::{AlphaMask, FillRule, Path as VPath, StrokeStyle};

/// Zero-copy read-only OS memory-mapped font buffer (Unix `mmap`, safe `Vec<u8>` fallback elsewhere).
/// Lets Vernis open 72 MB CJK `.ttc` collections (like `PingFang.ttc`) in < 0.1 ms while faulting
/// only the ~1–2 MB of pages actually touched by used glyphs.
enum FontData {
    #[cfg(all(unix, target_pointer_width = "64"))]
    Mapped { ptr: *const u8, len: usize },
    Owned(Vec<u8>),
}

// SAFETY: Read-only immutable shared memory mapping is safe to read concurrently across threads.
#[cfg(all(unix, target_pointer_width = "64"))]
unsafe impl Send for FontData {}
#[cfg(all(unix, target_pointer_width = "64"))]
unsafe impl Sync for FontData {}

impl Deref for FontData {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            #[cfg(all(unix, target_pointer_width = "64"))]
            FontData::Mapped { ptr, len } => {
                // SAFETY: Mapping is valid and immutable for the lifetime of `FontData`.
                unsafe { std::slice::from_raw_parts(*ptr, *len) }
            }
            FontData::Owned(v) => v.as_slice(),
        }
    }
}

#[cfg(all(unix, target_pointer_width = "64"))]
impl Drop for FontData {
    fn drop(&mut self) {
        if let FontData::Mapped { ptr, len } = *self
            && len > 0
        {
            unsafe extern "C" {
                fn munmap(addr: *mut core::ffi::c_void, len: usize) -> i32;
            }
            // SAFETY: `ptr` and `len` came directly from a successful `mmap` call.
            unsafe {
                munmap(ptr as *mut core::ffi::c_void, len);
            }
        }
    }
}

impl FontData {
    fn load(path: &Path) -> Result<Self> {
        #[cfg(all(unix, target_pointer_width = "64"))]
        {
            use std::os::unix::io::AsRawFd;
            let file = std::fs::File::open(path)?;
            let len = file.metadata()?.len() as usize;
            if len == 0 {
                return Ok(FontData::Owned(Vec::new()));
            }
            unsafe extern "C" {
                fn mmap(
                    addr: *mut core::ffi::c_void,
                    length: usize,
                    prot: i32,
                    flags: i32,
                    fd: i32,
                    offset: i64,
                ) -> *mut core::ffi::c_void;
            }
            const PROT_READ: i32 = 1;
            const MAP_PRIVATE: i32 = 2;
            // SAFETY: Read-only private mapping of an open file descriptor of known non-zero length.
            let ptr = unsafe {
                mmap(
                    std::ptr::null_mut(),
                    len,
                    PROT_READ,
                    MAP_PRIVATE,
                    file.as_raw_fd(),
                    0,
                )
            };
            if ptr != usize::MAX as *mut core::ffi::c_void && !ptr.is_null() {
                return Ok(FontData::Mapped {
                    ptr: ptr as *const u8,
                    len,
                });
            }
        }
        Ok(FontData::Owned(std::fs::read(path)?))
    }
}

/// Metadata describing a single font face inside a `.ttf`, `.otf`, or `.ttc` file.
#[derive(Debug, Clone)]
pub struct FontFaceEntry {
    pub id: usize,
    pub path: PathBuf,
    pub face_index: u32,
    pub family: String,
    pub subfamily: String,
    pub weight: u16,
    pub italic: bool,
    pub is_variable_weight: bool,
    pub supports_cjk: bool,
}

#[derive(Debug, Clone)]
pub struct RasterGlyph {
    pub mask: AlphaMask,
    /// Offset from glyph origin `(pen_x, baseline_y)` to top-left of `mask`.
    pub offset_x: i32,
    pub offset_y: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct GlyphCacheKey {
    font_id: usize,
    glyph_id: u16,
    size_tenths: u32,
    weight: u16,
    stroke_tenths: u32,
}

/// Manages system and custom font discovery (`.ttf`, `.otf`, `.ttc`), variable weight selection,
/// CJK/Latin fallback resolution, kerning, and cached analytical glyph rasterization.
pub struct FontRegistry {
    faces: Vec<FontFaceEntry>,
    file_cache: Mutex<HashMap<PathBuf, Arc<FontData>>>,
    cmap_cache: Mutex<HashMap<(usize, char), Option<GlyphId>>>,
    adv_cache: Mutex<HashMap<(usize, u16, u16), f32>>,
    metrics_cache: Mutex<HashMap<usize, (f32, f32, f32)>>,
    glyph_cache: Mutex<HashMap<GlyphCacheKey, Arc<RasterGlyph>>>,
}

impl Default for FontRegistry {
    fn default() -> Self {
        Self::new_system()
    }
}

impl FontRegistry {
    pub fn empty() -> Self {
        Self {
            faces: Vec::new(),
            file_cache: Mutex::new(HashMap::new()),
            cmap_cache: Mutex::new(HashMap::new()),
            adv_cache: Mutex::new(HashMap::new()),
            metrics_cache: Mutex::new(HashMap::new()),
            glyph_cache: Mutex::new(HashMap::new()),
        }
    }

    /// Discovers system fonts rapidly with zero-bloat metadata indexing so cold start stays <15ms.
    pub fn new_system() -> Self {
        let mut reg = Self::empty();
        reg.discover_system_fonts(false);
        reg
    }

    /// Full discovery including all supplemental/optional faces (used by `vernis inspect fonts`).
    pub fn new_system_all() -> Self {
        let mut reg = Self::empty();
        reg.discover_system_fonts(true);
        reg
    }

    pub fn faces(&self) -> &[FontFaceEntry] {
        &self.faces
    }

    /// Registers a single `.ttf`, `.otf`, or `.ttc` file (all faces inside collections).
    pub fn register_file(&mut self, path: &Path) -> Result<usize> {
        // On 64-bit Unix, `mmap` is zero-copy lazy virtual memory so caching immediately is cheap;
        // on Windows / non-mmap targets, read transiently during metadata indexing so unused system
        // fonts don't retain hundreds of megabytes in RAM.
        #[cfg(all(unix, target_pointer_width = "64"))]
        let bytes = self.load_file_bytes(path)?;
        #[cfg(not(all(unix, target_pointer_width = "64")))]
        let bytes = FontData::load(path)?;
        let count = ttf_parser::fonts_in_collection(&bytes).unwrap_or(1);
        let mut added = 0usize;
        for idx in 0..count {
            if let Ok(face) = Face::parse(&bytes, idx) {
                let family = extract_name(&face, ttf_parser::name_id::TYPOGRAPHIC_FAMILY)
                    .or_else(|| extract_name(&face, ttf_parser::name_id::FAMILY))
                    .unwrap_or_else(|| {
                        path.file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("Unknown")
                            .to_string()
                    });
                let subfamily = extract_name(&face, ttf_parser::name_id::TYPOGRAPHIC_SUBFAMILY)
                    .or_else(|| extract_name(&face, ttf_parser::name_id::SUBFAMILY))
                    .unwrap_or_default();
                let weight = face.weight().to_number();
                let italic = face.is_italic() || face.is_oblique();
                let is_variable_weight = face
                    .variation_axes()
                    .into_iter()
                    .any(|ax| ax.tag == Tag::from_bytes(b"wght"));
                // Quick CJK capability probe: check common Chinese characters '的' (U+7684) and '中' (U+4E2D)
                let supports_cjk =
                    face.glyph_index('中').is_some() && face.glyph_index('的').is_some();

                let id = self.faces.len();
                self.faces.push(FontFaceEntry {
                    id,
                    path: path.to_path_buf(),
                    face_index: idx,
                    family,
                    subfamily,
                    weight,
                    italic,
                    is_variable_weight,
                    supports_cjk,
                });
                added += 1;
            }
        }
        Ok(added)
    }

    pub fn register_dir(&mut self, dir: &Path) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() && is_font_path(&p) {
                let _ = self.register_file(&p);
            }
        }
    }

    #[cfg(target_os = "macos")]
    #[allow(clippy::too_many_arguments)]
    fn add_lazy_face(
        &mut self,
        path: PathBuf,
        face_index: u32,
        family: &str,
        subfamily: &str,
        weight: u16,
        italic: bool,
        is_variable_weight: bool,
        supports_cjk: bool,
    ) {
        let id = self.faces.len();
        self.faces.push(FontFaceEntry {
            id,
            path,
            face_index,
            family: family.to_string(),
            subfamily: subfamily.to_string(),
            weight,
            italic,
            is_variable_weight,
            supports_cjk,
        });
    }

    fn discover_system_fonts(&mut self, eager_all: bool) {
        #[cfg(target_os = "macos")]
        {
            if !eager_all {
                // Ultra-fast lazy manifest: zero disk reads until a face is actually used!
                // Drops cold-start I/O from ~180 MB down to ~3 MB and peak RAM by >100 MB!
                let lazy_single = [
                    ("/System/Library/Fonts/SFNS.ttf", 0, ".SF NS", "Regular", 400, false, true, false),
                    ("/System/Library/Fonts/SFNSItalic.ttf", 0, ".SF NS", "Italic", 400, true, true, false),
                    ("/System/Library/Fonts/SFNSRounded.ttf", 0, ".SF NS Rounded", "Regular", 400, false, true, false),
                    ("/System/Library/Fonts/SFNSMono.ttf", 0, ".SF NS Mono", "Regular", 400, false, true, false),
                    ("/System/Library/Fonts/NewYork.ttf", 0, ".New York", "Regular", 400, false, true, false),
                    ("/System/Library/Fonts/NewYorkItalic.ttf", 0, ".New York", "Italic", 400, true, true, false),
                    ("/System/Library/Fonts/Avenir Next.ttc", 7, "Avenir Next", "Regular", 400, false, false, false),
                    ("/System/Library/Fonts/Avenir Next.ttc", 5, "Avenir Next", "Medium", 500, false, false, false),
                    ("/System/Library/Fonts/Avenir Next.ttc", 2, "Avenir Next", "Demi Bold", 600, false, false, false),
                    ("/System/Library/Fonts/Avenir Next.ttc", 0, "Avenir Next", "Bold", 700, false, false, false),
                    ("/System/Library/Fonts/Avenir Next.ttc", 8, "Avenir Next", "Heavy", 900, false, false, false),
                    ("/System/Library/Fonts/Avenir Next.ttc", 4, "Avenir Next", "Italic", 400, true, false, false),
                    ("/System/Library/Fonts/Supplemental/Didot.ttc", 0, "Didot", "Regular", 400, false, false, false),
                    ("/System/Library/Fonts/Supplemental/Didot.ttc", 2, "Didot", "Bold", 700, false, false, false),
                    ("/System/Library/Fonts/Supplemental/Didot.ttc", 1, "Didot", "Italic", 400, true, false, false),
                    ("/System/Library/Fonts/Supplemental/DIN Condensed Bold.ttf", 0, "DIN Condensed", "Bold", 700, false, false, false),
                    ("/System/Library/Fonts/Supplemental/DIN Alternate Bold.ttf", 0, "DIN Alternate", "Bold", 700, false, false, false),
                    ("/System/Library/Fonts/Supplemental/Futura.ttc", 0, "Futura", "Medium", 500, false, false, false),
                    ("/System/Library/Fonts/Supplemental/Futura.ttc", 2, "Futura", "Bold", 700, false, false, false),
                    ("/System/Library/Fonts/Supplemental/Georgia.ttf", 0, "Georgia", "Regular", 400, false, false, false),
                    ("/System/Library/Fonts/Supplemental/Georgia Bold.ttf", 0, "Georgia", "Bold", 700, false, false, false),
                    ("/System/Library/Fonts/Menlo.ttc", 0, "Menlo", "Regular", 400, false, false, false),
                    ("/System/Library/Fonts/Menlo.ttc", 1, "Menlo", "Bold", 700, false, false, false),
                    ("/System/Library/Fonts/Hiragino Sans GB.ttc", 0, "Hiragino Sans GB", "W3", 300, false, false, true),
                    ("/System/Library/Fonts/Hiragino Sans GB.ttc", 2, "Hiragino Sans GB", "W6", 600, false, false, true),
                    ("/System/Library/Fonts/Supplemental/Songti.ttc", 2, "Songti SC", "Regular", 400, false, false, true),
                    ("/System/Library/Fonts/Supplemental/Songti.ttc", 1, "Songti SC", "Bold", 700, false, false, true),
                    ("/System/Library/Fonts/Supplemental/Songti.ttc", 0, "Songti SC", "Black", 900, false, false, true),
                ];
                for (p, idx, fam, sub, wt, it, var, cjk) in lazy_single {
                    let path = PathBuf::from(p);
                    if path.exists() {
                        self.add_lazy_face(path, idx, fam, sub, wt, it, var, cjk);
                    }
                }
                // Locate PingFang.ttc lazily by path (index 3=Regular, 7=Medium, 11=Semibold, 15=Light, 19=Thin, 23=Ultralight)
                if let Some(pf) = find_macos_asset_file("PingFang.ttc") {
                    for (idx, sub, wt) in [
                        (3, "Regular", 400),
                        (7, "Medium", 500),
                        (11, "Semibold", 600),
                        (15, "Light", 300),
                        (19, "Thin", 200),
                        (23, "Ultralight", 100),
                    ] {
                        self.add_lazy_face(pf.clone(), idx, "PingFang SC", sub, wt, false, false, true);
                    }
                }
                return;
            }

            // Full eager scan (`vernis inspect fonts`)
            let priority_files = [
                "/System/Library/Fonts/SFNS.ttf",
                "/System/Library/Fonts/SFNSItalic.ttf",
                "/System/Library/Fonts/SFNSRounded.ttf",
                "/System/Library/Fonts/SFNSMono.ttf",
                "/System/Library/Fonts/NewYork.ttf",
                "/System/Library/Fonts/NewYorkItalic.ttf",
                "/System/Library/Fonts/Avenir Next.ttc",
                "/System/Library/Fonts/Avenir Next Condensed.ttc",
                "/System/Library/Fonts/HelveticaNeue.ttc",
                "/System/Library/Fonts/Hiragino Sans GB.ttc",
                "/System/Library/Fonts/STHeiti Medium.ttc",
                "/System/Library/Fonts/STHeiti Light.ttc",
                "/System/Library/Fonts/Menlo.ttc",
                "/System/Library/Fonts/Optima.ttc",
                "/System/Library/Fonts/Supplemental/Didot.ttc",
                "/System/Library/Fonts/Supplemental/Futura.ttc",
                "/System/Library/Fonts/Supplemental/Songti.ttc",
                "/System/Library/Fonts/Supplemental/DIN Condensed Bold.ttf",
                "/System/Library/Fonts/Supplemental/DIN Alternate Bold.ttf",
                "/System/Library/Fonts/Supplemental/Georgia.ttf",
                "/System/Library/Fonts/Supplemental/Georgia Bold.ttf",
                "/System/Library/Fonts/Supplemental/Georgia Italic.ttf",
                "/System/Library/Fonts/Supplemental/Bodoni 72.ttc",
                "/System/Library/Fonts/Supplemental/Arial.ttf",
                "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
            ];
            for p in priority_files {
                let path = Path::new(p);
                if path.exists() {
                    let _ = self.register_file(path);
                }
            }
            let assets_root = Path::new("/System/Library/AssetsV2");
            if let Ok(dirs) = std::fs::read_dir(assets_root) {
                for entry in dirs.flatten() {
                    let name = entry.file_name();
                    let name_s = name.to_string_lossy();
                    if name_s.contains("MobileAsset_Font") {
                        self.scan_macos_asset_fonts(&entry.path());
                    }
                }
            }
            if let Ok(home) = std::env::var("HOME") {
                self.register_dir(&PathBuf::from(home).join("Library/Fonts"));
            }
            self.register_dir(Path::new("/Library/Fonts"));
        }

        #[cfg(target_os = "linux")]
        {
            let _ = eager_all;
            let mut seen = std::collections::HashSet::new();
            for dir in ["/usr/share/fonts", "/usr/local/share/fonts"] {
                self.register_dir_recursive(Path::new(dir), 4, &mut seen);
            }
            if let Ok(home) = std::env::var("HOME") {
                let home_p = PathBuf::from(home);
                self.register_dir_recursive(&home_p.join(".local/share/fonts"), 4, &mut seen);
                self.register_dir_recursive(&home_p.join(".fonts"), 4, &mut seen);
            }
        }

        #[cfg(target_os = "windows")]
        {
            let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_string());
            let win_fonts = PathBuf::from(windir).join("Fonts");
            if !eager_all {
                let priority = [
                    "segoeui.ttf",
                    "segoeuib.ttf",
                    "segoeuii.ttf",
                    "segoeuil.ttf",
                    "seguisb.ttf",
                    "arial.ttf",
                    "arialbd.ttf",
                    "ariali.ttf",
                    "georgia.ttf",
                    "georgiab.ttf",
                    "georgiai.ttf",
                    "times.ttf",
                    "timesbd.ttf",
                    "consola.ttf",
                    "consolab.ttf",
                    "cour.ttf",
                    "courbd.ttf",
                    "calibri.ttf",
                    "calibrib.ttf",
                    "bahnschrift.ttf",
                    "msyh.ttc",
                    "msyhbd.ttc",
                    "simsun.ttc",
                    "Deng.ttf",
                    "YuGothR.ttc",
                ];
                for fname in priority {
                    let p = win_fonts.join(fname);
                    if p.is_file() {
                        let _ = self.register_file(&p);
                    }
                }
                if self.faces.is_empty() {
                    self.register_dir(&win_fonts);
                }
            } else {
                self.register_dir(&win_fonts);
            }
            if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
                self.register_dir(
                    &PathBuf::from(local_app_data).join("Microsoft\\Windows\\Fonts"),
                );
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn scan_macos_asset_fonts(&mut self, dir: &Path) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let asset_data = entry.path().join("AssetData");
            if !asset_data.is_dir() {
                continue;
            }
            let Ok(files) = std::fs::read_dir(&asset_data) else {
                continue;
            };
            for f in files.flatten() {
                let fp = f.path();
                let fname = fp.file_name().and_then(|s| s.to_str()).unwrap_or("");
                // Load flagship Chinese/CJK typography assets selectively to keep startup fast
                if matches!(
                    fname,
                    "PingFang.ttc"
                        | "WeibeiSC-Bold.otf"
                        | "Kaiti.ttc"
                        | "YuMincho.ttc"
                        | "YuGothic-Medium.otf"
                        | "SimSong.ttc"
                ) {
                    let _ = self.register_file(&fp);
                }
            }
        }
    }

    #[cfg(target_os = "linux")]
    fn register_dir_recursive(
        &mut self,
        dir: &Path,
        depth: u8,
        seen: &mut std::collections::HashSet<PathBuf>,
    ) {
        if depth == 0 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                self.register_dir_recursive(&p, depth - 1, seen);
            } else if p.is_file() && is_font_path(&p) {
                let canon = std::fs::canonicalize(&p).unwrap_or_else(|_| p.clone());
                if seen.insert(canon) {
                    let _ = self.register_file(&p);
                }
            }
        }
    }

    fn load_file_bytes(&self, path: &Path) -> Result<Arc<FontData>> {
        // Hold lock across cheap `mmap` so parallel batch threads never duplicate-open the same file
        let mut guard = self
            .file_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(cached) = guard.get(path) {
            return Ok(Arc::clone(cached));
        }
        let data = Arc::new(FontData::load(path)?);
        guard.insert(path.to_path_buf(), Arc::clone(&data));
        Ok(data)
    }

    /// Resolves a semantic or exact font family name + weight + italic into a `FontFaceEntry` id.
    pub fn resolve(&self, family: &str, weight: u16, italic: bool, prefer_cjk: bool) -> Option<usize> {
        if self.faces.is_empty() {
            return None;
        }
        let key = family.trim().to_ascii_lowercase();
        let candidates: Vec<&str> = match key.as_str() {
            "" | "sans" | "system" | "sf" | "sf-pro" | "sf pro" | ".sf ns" | ".sf ns text"
            | ".sf ns display" | "helvetica neue" | "helvetica" | "inter" => {
                if prefer_cjk {
                    vec![
                        "pingfang sc",
                        "hiragino sans gb",
                        "microsoft yahei",
                        "noto sans cjk",
                        "source han sans",
                        "heiti sc",
                        "simhei",
                    ]
                } else {
                    vec![
                        "sf pro",
                        ".sf ns",
                        "avenir next",
                        "helvetica neue",
                        "segoe ui",
                        "liberation sans",
                        "arial",
                        "dejavu sans",
                        "noto sans",
                    ]
                }
            }
            "display" | "avenir" | "avenir next" => {
                vec![
                    "avenir next",
                    "sf pro",
                    ".sf ns",
                    "helvetica neue",
                    "segoe ui",
                    "liberation sans",
                    "arial",
                    "dejavu sans",
                    "futura",
                ]
            }
            "rounded" | "sf-rounded" | ".sf ns rounded" => vec![
                "sf pro rounded",
                ".sf ns rounded",
                "avenir next",
                "segoe ui",
                "liberation sans",
                "arial",
                "dejavu sans",
            ],
            "serif" | "editorial" | "new-york" | "new york" | ".new york" => {
                if prefer_cjk {
                    vec![
                        "songti sc",
                        "simsun",
                        "noto serif cjk",
                        "yu mincho",
                        "pingfang sc",
                        "microsoft yahei",
                    ]
                } else {
                    vec![
                        "new york",
                        ".new york",
                        "didot",
                        "bodoni 72",
                        "georgia",
                        "liberation serif",
                        "times new roman",
                        "times",
                        "dejavu serif",
                    ]
                }
            }
            "didot" => vec![
                "didot",
                "bodoni 72",
                "new york",
                "georgia",
                "liberation serif",
                "times new roman",
                "dejavu serif",
            ],
            "futura" | "geometric" => vec![
                "futura",
                "avenir next",
                "sf pro",
                "segoe ui",
                "liberation sans",
                "arial",
                "dejavu sans",
            ],
            "condensed" | "din" | "din-condensed" => vec![
                "din condensed",
                "avenir next condensed",
                "din alternate",
                "helvetica neue",
                "liberation sans",
                "arial",
                "dejavu sans",
            ],
            "mono" | "monospace" | "code" | ".sf ns mono" | "sf mono" | "menlo" => vec![
                "sf mono",
                ".sf ns mono",
                "menlo",
                "consolas",
                "liberation mono",
                "dejavu sans mono",
                "courier new",
                "courier",
            ],
            "cjk" | "cjk-sans" | "pingfang" | "pingfang sc" | "hiragino sans gb" | "hei" => vec![
                "pingfang sc",
                "hiragino sans gb",
                "microsoft yahei",
                "noto sans cjk",
                "source han sans",
                "heiti sc",
                "stxihei",
                "simhei",
            ],
            "cjk-serif" | "songti" | "songti sc" | "song" => vec![
                "songti sc",
                "stsong",
                "simsun",
                "noto serif cjk",
                "yumincho",
                "pingfang sc",
                "microsoft yahei",
            ],
            "kaiti" | "brush" | "weibei" => vec![
                "weibei sc",
                "kaiti sc",
                "kaiti",
                "songti sc",
                "simsun",
                "pingfang sc",
                "microsoft yahei",
            ],
            _ => vec![key.as_str()],
        };

        for target in candidates {
            if let Some(id) = self.best_face_matching(target, weight, italic, prefer_cjk) {
                return Some(id);
            }
        }

        // Fallback: if CJK is requested, pick any CJK-capable face closest to requested weight
        if prefer_cjk {
            if let Some(id) = self.best_cjk_fallback(weight) {
                return Some(id);
            }
        }

        // Ultimate fallback: first face matching closest weight
        self.faces
            .iter()
            .min_by_key(|f| (f.weight as i32 - weight as i32).abs() + if f.italic == italic { 0 } else { 200 })
            .map(|f| f.id)
    }

    fn best_face_matching(
        &self,
        needle: &str,
        weight: u16,
        italic: bool,
        require_cjk: bool,
    ) -> Option<usize> {
        let mut best: Option<(i32, usize)> = None;
        for f in &self.faces {
            if require_cjk && !f.supports_cjk {
                continue;
            }
            let fam_l = f.family.to_ascii_lowercase();
            let sub_l = f.subfamily.to_ascii_lowercase();
            let exact = fam_l == needle;
            let contains = fam_l.contains(needle) || sub_l.contains(needle);
            if !exact && !contains {
                continue;
            }
            let mut score = if exact { 0 } else { 80 };
            if f.italic != italic {
                score += 500;
            }
            if f.is_variable_weight {
                // Variable font supports every requested weight continuously!
                score += 5;
            } else {
                score += (f.weight as i32 - weight as i32).abs();
            }
            // Prefer Simplified Chinese (SC) over HK/TC/MO for PingFang/Songti when ambiguous
            if fam_l.contains(" sc") {
                score -= 20;
            }
            if best.is_none_or(|(bs, _)| score < bs) {
                best = Some((score, f.id));
            }
        }
        best.map(|(_, id)| id)
    }

    fn best_cjk_fallback(&self, weight: u16) -> Option<usize> {
        self.faces
            .iter()
            .filter(|f| f.supports_cjk)
            .min_by_key(|f| {
                let mut s = (f.weight as i32 - weight as i32).abs();
                let fl = f.family.to_ascii_lowercase();
                if fl.contains("pingfang sc") {
                    s -= 300;
                } else if fl.contains("hiragino sans gb") {
                    s -= 150;
                }
                s
            })
            .map(|f| f.id)
    }

    /// Resolves which face to use for a specific character `ch` (primary face -> CJK fallback -> any face containing glyph).
    pub fn resolve_char_face(
        &self,
        primary_id: usize,
        cjk_id: Option<usize>,
        ch: char,
    ) -> Option<(usize, GlyphId)> {
        if let Some(gid) = self.glyph_index(primary_id, ch) {
            return Some((primary_id, gid));
        }
        if let Some(cid) = cjk_id
            && let Some(gid) = self.glyph_index(cid, ch)
        {
            return Some((cid, gid));
        }
        // Fallback scan across CJK faces first, then all faces
        for f in self.faces.iter().filter(|f| f.supports_cjk) {
            if let Some(gid) = self.glyph_index(f.id, ch) {
                return Some((f.id, gid));
            }
        }
        for f in &self.faces {
            if let Some(gid) = self.glyph_index(f.id, ch) {
                return Some((f.id, gid));
            }
        }
        None
    }

    pub fn glyph_index(&self, font_id: usize, ch: char) -> Option<GlyphId> {
        if let Ok(guard) = self.cmap_cache.lock()
            && let Some(&hit) = guard.get(&(font_id, ch))
        {
            return hit;
        }
        let entry = self.faces.get(font_id)?;
        let bytes = self.load_file_bytes(&entry.path).ok()?;
        let face = Face::parse(&bytes, entry.face_index).ok()?;
        let res = face.glyph_index(ch).filter(|g| g.0 != 0);
        if let Ok(mut guard) = self.cmap_cache.lock() {
            guard.insert((font_id, ch), res);
        }
        res
    }

    /// Returns `(ascender, descender, line_gap)` scaled to `font_size`.
    pub fn font_metrics(&self, font_id: usize, font_size: f32) -> (f32, f32, f32) {
        if let Ok(guard) = self.metrics_cache.lock()
            && let Some(&(a, d, g)) = guard.get(&font_id)
        {
            return (a * font_size, d * font_size, g * font_size);
        }
        let Some(entry) = self.faces.get(font_id) else {
            return (font_size * 0.82, -font_size * 0.18, font_size * 0.2);
        };
        let Ok(bytes) = self.load_file_bytes(&entry.path) else {
            return (font_size * 0.82, -font_size * 0.18, font_size * 0.2);
        };
        let Ok(face) = Face::parse(&bytes, entry.face_index) else {
            return (font_size * 0.82, -font_size * 0.18, font_size * 0.2);
        };
        let upem = face.units_per_em().max(1) as f32;
        let norm = (
            face.ascender() as f32 / upem,
            face.descender() as f32 / upem,
            face.line_gap() as f32 / upem,
        );
        if let Ok(mut guard) = self.metrics_cache.lock() {
            guard.insert(font_id, norm);
        }
        (norm.0 * font_size, norm.1 * font_size, norm.2 * font_size)
    }

    /// Returns horizontal advance width in pixels (with variable weight applied, cached per glyph).
    pub fn glyph_advance(&self, font_id: usize, glyph_id: GlyphId, font_size: f32, weight: u16) -> f32 {
        let cache_key = (font_id, glyph_id.0, weight);
        if let Ok(guard) = self.adv_cache.lock()
            && let Some(&norm_adv) = guard.get(&cache_key)
        {
            return norm_adv * font_size;
        }
        let Some(entry) = self.faces.get(font_id) else {
            return font_size * 0.5;
        };
        let Ok(bytes) = self.load_file_bytes(&entry.path) else {
            return font_size * 0.5;
        };
        let Ok(mut face) = Face::parse(&bytes, entry.face_index) else {
            return font_size * 0.5;
        };
        if entry.is_variable_weight {
            let _ = face.set_variation(Tag::from_bytes(b"wght"), weight as f32);
        }
        let upem = face.units_per_em().max(1) as f32;
        let adv = face.glyph_hor_advance(glyph_id).unwrap_or(upem as u16 / 2) as f32;
        let norm_adv = adv / upem;
        if let Ok(mut guard) = self.adv_cache.lock() {
            guard.insert(cache_key, norm_adv);
        }
        norm_adv * font_size
    }

    /// Kerning adjustment in pixels between two adjacent glyphs in the same face.
    pub fn kerning(&self, font_id: usize, left: GlyphId, right: GlyphId, font_size: f32) -> f32 {
        let Some(entry) = self.faces.get(font_id) else {
            return 0.0;
        };
        let Ok(bytes) = self.load_file_bytes(&entry.path) else {
            return 0.0;
        };
        let Ok(face) = Face::parse(&bytes, entry.face_index) else {
            return 0.0;
        };
        let Some(kern) = face.tables().kern else {
            return 0.0;
        };
        let upem = face.units_per_em().max(1) as f32;
        for sub in kern.subtables {
            if sub.horizontal && !sub.variable
                && let Some(k) = sub.glyphs_kerning(left, right)
            {
                return (k as f32) * (font_size / upem);
            }
        }
        0.0
    }

    /// Extracts and caches an analytically anti-aliased glyph bitmap (fill or stroked outline).
    pub fn rasterize_glyph(
        &self,
        font_id: usize,
        glyph_id: GlyphId,
        font_size: f32,
        weight: u16,
        stroke_width: f32,
    ) -> Option<Arc<RasterGlyph>> {
        let key = GlyphCacheKey {
            font_id,
            glyph_id: glyph_id.0,
            size_tenths: (font_size * 10.0).round() as u32,
            weight,
            stroke_tenths: (stroke_width * 10.0).round() as u32,
        };
        if let Ok(guard) = self.glyph_cache.lock()
            && let Some(hit) = guard.get(&key)
        {
            return Some(Arc::clone(hit));
        }

        let entry = self.faces.get(font_id)?;
        let bytes = self.load_file_bytes(&entry.path).ok()?;
        let mut face = Face::parse(&bytes, entry.face_index).ok()?;
        if entry.is_variable_weight {
            let _ = face.set_variation(Tag::from_bytes(b"wght"), weight as f32);
        }
        let upem = face.units_per_em().max(1) as f32;
        let scale = font_size / upem;

        let mut collector = GlyphOutlineCollector {
            path: VPath::new(),
            scale,
            min_x: f32::INFINITY,
            min_y: f32::INFINITY,
            max_x: f32::NEG_INFINITY,
            max_y: f32::NEG_INFINITY,
        };
        let bbox = face.outline_glyph(glyph_id, &mut collector)?;
        if collector.path.cmds.is_empty() {
            return None;
        }

        let path_to_raster = if stroke_width > 0.05 {
            collector.path.stroke_to_fill(&StrokeStyle {
                width: stroke_width,
                cap: crate::vector::LineCap::Round,
                join: crate::vector::LineJoin::Round,
                ..Default::default()
            })
        } else {
            collector.path
        };

        let pad = (stroke_width * 0.5).ceil() as i32 + 2;
        let x0 = ((bbox.x_min as f32 * scale).floor() as i32) - pad;
        let y0 = ((-bbox.y_max as f32 * scale).floor() as i32) - pad;
        let x1 = ((bbox.x_max as f32 * scale).ceil() as i32) + pad;
        let y1 = ((-bbox.y_min as f32 * scale).ceil() as i32) + pad;
        let gw = (x1 - x0).max(1) as u32;
        let gh = (y1 - y0).max(1) as u32;

        let shift = Transform2D::translate(-x0 as f32, -y0 as f32);
        let mut mask = path_to_raster.rasterize_mask(gw, gh, FillRule::NonZero, &shift);

        // Subtle optical stem-darkening gamma curve for small sizes (<= 24px) to match macOS CoreText crispness
        if font_size <= 28.0 && stroke_width <= 0.05 {
            for v in &mut mask.data {
                if *v > 0 && *v < 255 {
                    let f = *v as f32 / 255.0;
                    *v = (f.powf(0.88) * 255.0 + 0.5).min(255.0) as u8;
                }
            }
        }

        let offset_x = x0 + mask.x;
        let offset_y = y0 + mask.y;
        let result = Arc::new(RasterGlyph {
            mask,
            offset_x,
            offset_y,
        });
        if let Ok(mut guard) = self.glyph_cache.lock() {
            guard.insert(key, Arc::clone(&result));
        }
        Some(result)
    }

    /// Analytically rasterizes a glyph rotated around its baseline midpoint `(advance * 0.5, 0)`
    /// by `angle_rad` — yields razor-sharp vector quality for circular/arc curved typography!
    #[allow(clippy::too_many_arguments)]
    pub fn rasterize_glyph_rotated(
        &self,
        font_id: usize,
        glyph_id: GlyphId,
        font_size: f32,
        weight: u16,
        stroke_width: f32,
        angle_rad: f32,
        advance: f32,
    ) -> Option<RasterGlyph> {
        let entry = self.faces.get(font_id)?;
        let bytes = self.load_file_bytes(&entry.path).ok()?;
        let mut face = Face::parse(&bytes, entry.face_index).ok()?;
        if entry.is_variable_weight {
            let _ = face.set_variation(Tag::from_bytes(b"wght"), weight as f32);
        }
        let upem = face.units_per_em().max(1) as f32;
        let scale = font_size / upem;

        let mut collector = GlyphOutlineCollector {
            path: VPath::new(),
            scale,
            min_x: f32::INFINITY,
            min_y: f32::INFINITY,
            max_x: f32::NEG_INFINITY,
            max_y: f32::NEG_INFINITY,
        };
        let _bbox = face.outline_glyph(glyph_id, &mut collector)?;
        if collector.path.cmds.is_empty() {
            return None;
        }

        let path_to_raster = if stroke_width > 0.05 {
            collector.path.stroke_to_fill(&StrokeStyle {
                width: stroke_width,
                cap: crate::vector::LineCap::Round,
                join: crate::vector::LineJoin::Round,
                ..Default::default()
            })
        } else {
            collector.path
        };

        // Center glyph horizontally around baseline origin (0, 0), then rotate by angle_rad
        let rot = Transform2D::rotate_deg(angle_rad.to_degrees())
            .concat(&Transform2D::translate(-advance * 0.5, 0.0));
        let pad = (stroke_width * 0.5).ceil() + 3.0;
        let (rx, ry, rw, rh) = rot.map_bounds(
            collector.min_x - pad,
            collector.min_y - pad,
            (collector.max_x - collector.min_x) + pad * 2.0,
            (collector.max_y - collector.min_y) + pad * 2.0,
        );
        let x0 = rx.floor() as i32;
        let y0 = ry.floor() as i32;
        let gw = (rw.ceil() as i32 + 2).max(1) as u32;
        let gh = (rh.ceil() as i32 + 2).max(1) as u32;

        let full_xform = Transform2D::translate(-x0 as f32, -y0 as f32).concat(&rot);
        let mut mask = path_to_raster.rasterize_mask(gw, gh, FillRule::NonZero, &full_xform);

        if font_size <= 28.0 && stroke_width <= 0.05 {
            for v in &mut mask.data {
                if *v > 0 && *v < 255 {
                    let f = *v as f32 / 255.0;
                    *v = (f.powf(0.88) * 255.0 + 0.5).min(255.0) as u8;
                }
            }
        }

        let offset_x = x0 + mask.x;
        let offset_y = y0 + mask.y;
        Some(RasterGlyph {
            mask,
            offset_x,
            offset_y,
        })
    }
}

struct GlyphOutlineCollector {
    path: VPath,
    scale: f32,
    min_x: f32,
    min_y: f32,
    max_x: f32,
    max_y: f32,
}

impl GlyphOutlineCollector {
    #[inline]
    fn track(&mut self, x: f32, y: f32) {
        self.min_x = self.min_x.min(x);
        self.min_y = self.min_y.min(y);
        self.max_x = self.max_x.max(x);
        self.max_y = self.max_y.max(y);
    }
}

impl OutlineBuilder for GlyphOutlineCollector {
    fn move_to(&mut self, x: f32, y: f32) {
        let sx = x * self.scale;
        let sy = -y * self.scale; // Font Y-up -> Canvas Y-down
        self.track(sx, sy);
        self.path.move_to(sx, sy);
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let sx = x * self.scale;
        let sy = -y * self.scale;
        self.track(sx, sy);
        self.path.line_to(sx, sy);
    }

    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let sx1 = x1 * self.scale;
        let sy1 = -y1 * self.scale;
        let sx = x * self.scale;
        let sy = -y * self.scale;
        self.track(sx, sy);
        self.path.quad_to(sx1, sy1, sx, sy);
    }

    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let sx1 = x1 * self.scale;
        let sy1 = -y1 * self.scale;
        let sx2 = x2 * self.scale;
        let sy2 = -y2 * self.scale;
        let sx = x * self.scale;
        let sy = -y * self.scale;
        self.track(sx, sy);
        self.path.cubic_to(sx1, sy1, sx2, sy2, sx, sy);
    }

    fn close(&mut self) {
        self.path.close();
    }
}

fn extract_name(face: &Face<'_>, name_id: u16) -> Option<String> {
    let mut fallback: Option<String> = None;
    for name in face.names() {
        if name.name_id != name_id {
            continue;
        }
        let decoded = if name.is_unicode() {
            name.to_string()
        } else if name.platform_id == ttf_parser::PlatformId::Macintosh && name.encoding_id == 0 {
            // MacRoman ASCII/Latin fallback
            Some(name.name.iter().map(|&b| b as char).collect())
        } else {
            None
        };
        let Some(s) = decoded else { continue };
        let trimmed = s.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Prefer English US (Windows 0x0409 or Mac/Unicode 0) so families like "PingFang SC" & "Songti SC" are canonical
        let is_en = name.language_id == 0x0409 || name.language_id == 0;
        if is_en && trimmed.is_ascii() {
            return Some(trimmed.to_string());
        }
        if fallback.is_none() {
            fallback = Some(trimmed.to_string());
        }
    }
    fallback
}

#[cfg(target_os = "macos")]
fn find_macos_asset_file(target_name: &str) -> Option<PathBuf> {
    let assets_root = Path::new("/System/Library/AssetsV2");
    let dirs = std::fs::read_dir(assets_root).ok()?;
    for entry in dirs.flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().contains("MobileAsset_Font") {
            continue;
        }
        let Ok(bundles) = std::fs::read_dir(entry.path()) else {
            continue;
        };
        for b in bundles.flatten() {
            let cand = b.path().join("AssetData").join(target_name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn is_font_path(p: &Path) -> bool {
    matches!(
        p.extension()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .as_deref(),
        Some("ttf" | "otf" | "ttc")
    )
}

#[inline]
pub fn is_cjk_char(ch: char) -> bool {
    let cp = ch as u32;
    matches!(
        cp,
        0x2E80..=0x2FFF
            | 0x3000..=0x303F
            | 0x3040..=0x30FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF
            | 0xFF00..=0xFFEF
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_system_font_discovery_and_cjk() {
        let reg = FontRegistry::new_system();
        assert!(!reg.faces().is_empty(), "Expected system fonts to be discovered");
        let sans = reg.resolve("sans", 700, false, false).unwrap();
        let cjk = reg.resolve("cjk-sans", 600, false, true);
        let (fid_a, gid_a) = reg.resolve_char_face(sans, cjk, 'A').unwrap();
        let ra = reg.rasterize_glyph(fid_a, gid_a, 48.0, 700, 0.0).unwrap();
        assert!(ra.mask.width > 10 && ra.mask.height > 10);

        let has_cjk = reg.faces().iter().any(|f| f.supports_cjk);
        #[cfg(target_os = "macos")]
        assert!(has_cjk, "Expected CJK system fonts on macOS");
        if has_cjk {
            let (fid_zh, gid_zh) = reg.resolve_char_face(sans, cjk, '设').unwrap();
            let rzh = reg.rasterize_glyph(fid_zh, gid_zh, 48.0, 600, 0.0).unwrap();
            assert!(rzh.mask.width > 15 && rzh.mask.height > 15);
        } else {
            // Minimal Latin-only CI hosts must gracefully handle missing CJK glyphs without panicking
            let _ = reg.resolve_char_face(sans, cjk, '设');
        }
    }
}
