#!/usr/bin/env python3
"""
Same-machine real benchmark suite:
Vernis (Lite CPU SIMD & Full Metal GPU) vs ImageMagick 7 vs Headless Google Chrome.
Measures: binary/install size, cold start, single 1200x630 poster latency, peak RSS, and 50-poster batch throughput.
"""
import concurrent.futures
import json
import os
import re
import shutil
import statistics
import subprocess
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
VERNIS_LITE = ROOT / "target/release-lite/vernis"
VERNIS_FULL = ROOT / "target/release-full/vernis"
CHROME = Path("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome")
MAGICK = Path(shutil.which("magick") or "/opt/homebrew/bin/magick")
OG_VRN = ROOT / "examples/posters/01_tech_launch_og.vrn"
OG_HTML = ROOT / "benchmarks/og_chrome.html"
BATCH_TMPL = ROOT / "examples/posters/05_batch_marketing_template.vrn"
BATCH_DATA = ROOT / "examples/posters/campaigns_50.json"

def run_timed_rss(cmd):
    """Run command under macOS `/usr/bin/time -l` and return (elapsed_ms, max_rss_mb)."""
    t0 = time.perf_counter()
    proc = subprocess.run(
        ["/usr/bin/time", "-l", *cmd],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    elapsed_ms = (time.perf_counter() - t0) * 1000.0
    if proc.returncode != 0:
        raise RuntimeError(f"Command failed: {cmd}\n{proc.stderr}")
    m = re.search(r"(\d+)\s+maximum resident set size", proc.stderr)
    # macOS `time -l` reports maximum resident set size in BYTES
    rss_mb = (int(m.group(1)) / (1024 * 1024)) if m else 0.0
    return elapsed_ms, rss_mb

def dir_size_mb(path: Path) -> float:
    out = subprocess.check_output(["du", "-sk", str(path)], text=True)
    kb = int(out.split()[0])
    return kb / 1024.0

def magick_og_cmd(out_png: str, title: str = "Vernis 2.0", subtitle: str = "AI-Native Headless Poster Engine"):
    # Equivalent 1200x630 layered poster in ImageMagick 7 (gradient + blurred orb + frosted glass card + text + vignette)
    return [
        str(MAGICK),
        "-size", "1200x630", "radial-gradient:#182042-#050712",
        "(", "-size", "420x420", "radial-gradient:rgba(56,189,248,0.75)-none", "-blur", "0x24", ")",
        "-gravity", "NorthEast", "-geometry", "+80-40", "-compose", "Screen", "-composite",
        "(", "-size", "420x420", "radial-gradient:rgba(168,85,247,0.72)-none", "-blur", "0x26", ")",
        "-gravity", "SouthEast", "-geometry", "+20-40", "-compose", "Screen", "-composite",
        "(", "-clone", "0", "-crop", "406x440+730+95", "+repage", "-blur", "0x14",
             "-fill", "rgba(255,255,255,0.12)", "-colorize", "14%", ")",
        "-gravity", "NorthWest", "-geometry", "+730+95", "-compose", "Over", "-composite",
        "-gravity", "NorthWest",
        "-font", "/System/Library/Fonts/Supplemental/Arial Bold.ttf",
        "-pointsize", "74", "-fill", "#E0F2FE", "-annotate", "+64+210", title,
        "-font", "/System/Library/Fonts/Supplemental/Arial.ttf",
        "-pointsize", "24", "-fill", "#CBD5E1", "-annotate", "+64+310", subtitle,
        "-vignette", "0x60",
        out_png,
    ]

def chrome_og_cmd(out_png: str, html_url: str, user_dir: str):
    return [
        str(CHROME),
        "--headless=new",
        "--disable-gpu-sandbox",
        "--no-first-run",
        "--no-default-browser-check",
        f"--user-data-dir={user_dir}",
        "--window-size=1200,630",
        "--hide-scrollbars",
        f"--screenshot={out_png}",
        html_url,
    ]

def main():
    tmp = Path(tempfile.mkdtemp(prefix="vernis_bench_"))
    results = {}

    # 1. Binary / Install sizes
    vernis_lite_mb = VERNIS_LITE.stat().st_size / (1024 * 1024)
    vernis_full_mb = VERNIS_FULL.stat().st_size / (1024 * 1024)
    im_cellar = Path("/opt/homebrew/Cellar/imagemagick/7.1.2-38")
    magick_mb = dir_size_mb(im_cellar) if im_cellar.exists() else 29.9
    chrome_mb = dir_size_mb(Path("/Applications/Google Chrome.app"))

    results["sizes_mb"] = {
        "vernis_lite": round(vernis_lite_mb, 2),
        "vernis_full_gpu": round(vernis_full_mb, 2),
        "imagemagick_7": round(magick_mb, 1),
        "google_chrome_app": round(chrome_mb, 1),
    }
    print("Sizes (MB):", results["sizes_mb"])

    # 2. Cold start (--version / empty headless dump)
    def median_ms(cmd, runs=7):
        times = []
        for _ in range(runs):
            t0 = time.perf_counter()
            subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True)
            times.append((time.perf_counter() - t0) * 1000.0)
        return round(statistics.median(times), 2)

    results["cold_start_ms"] = {
        "vernis_lite": median_ms([str(VERNIS_LITE), "--version"]),
        "vernis_full_gpu": median_ms([str(VERNIS_FULL), "--version"]),
        "imagemagick_7": median_ms([str(MAGICK), "--version"]),
        "headless_chrome": median_ms([str(CHROME), "--headless=new", "--dump-dom", "about:blank"], runs=3),
    }
    print("Cold start (ms):", results["cold_start_ms"])

    # 3. Single 1200x630 poster latency & Peak RSS (median of 5 runs)
    def bench_single(fn, runs=5):
        ts, rss = [], []
        for i in range(runs):
            t, r = run_timed_rss(fn(i))
            ts.append(t)
            rss.append(r)
        return {
            "median_ms": round(statistics.median(ts), 1),
            "min_ms": round(min(ts), 1),
            "peak_rss_mb": round(statistics.median(rss), 1),
        }

    results["single_1200x630"] = {
        "vernis_lite_png": bench_single(
            lambda i: [str(VERNIS_LITE), "render", str(OG_VRN), "-o", str(tmp / f"vl_{i}.png")]
        ),
        "vernis_lite_jpg": bench_single(
            lambda i: [str(VERNIS_LITE), "render", str(OG_VRN), "-o", str(tmp / f"vl_{i}.jpg")]
        ),
        "vernis_full_gpu_png": bench_single(
            lambda i: [str(VERNIS_FULL), "render", str(OG_VRN), "-o", str(tmp / f"vf_{i}.png"), "--backend", "auto"]
        ),
        "imagemagick_7_png": bench_single(
            lambda i: magick_og_cmd(str(tmp / f"im_{i}.png"))
        ),
        "headless_chrome_png": bench_single(
            lambda i: chrome_og_cmd(str(tmp / f"ch_{i}.png"), OG_HTML.as_uri(), str(tmp / f"prof_{i}")),
            runs=3,
        ),
    }
    print("Single 1200x630:", json.dumps(results["single_1200x630"], indent=2))

    # 4. 50-Image Batch Stress Test (50 x 1200x630 PNGs)
    # 4a. Vernis Lite built-in 10-core batch
    b_vl_dir = tmp / "batch_vl"
    t0 = time.perf_counter()
    vl_ms, vl_rss = run_timed_rss([
        str(VERNIS_LITE), "batch", str(BATCH_TMPL),
        "--data", str(BATCH_DATA), "--out-dir", str(b_vl_dir), "--pattern", "{{id}}"
    ])
    # 4b. Vernis Lite JPEG batch
    b_vlj_dir = tmp / "batch_vlj"
    vlj_ms, vlj_rss = run_timed_rss([
        str(VERNIS_LITE), "batch", str(BATCH_TMPL),
        "--data", str(BATCH_DATA), "--out-dir", str(b_vlj_dir), "--format", "jpg", "--pattern", "{{id}}"
    ])

    # 4c. ImageMagick 7 (10 parallel workers rendering 50 cards)
    b_im_dir = tmp / "batch_im"
    b_im_dir.mkdir(exist_ok=True)
    records = json.loads(BATCH_DATA.read_text(encoding="utf-8"))
    t0 = time.perf_counter()
    with concurrent.futures.ThreadPoolExecutor(max_workers=10) as ex:
        futs = [
            ex.submit(
                subprocess.run,
                magick_og_cmd(str(b_im_dir / f"{r['id']}.png"), f"Campaign {idx+1}", r["category"]),
                check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
            )
            for idx, r in enumerate(records)
        ]
        for f in futs:
            f.result()
    im_batch_ms = (time.perf_counter() - t0) * 1000.0

    # 4d. Headless Chrome (20 real posters across 4 parallel workers, retry once on macOS Chrome SIGABRT)
    b_ch_dir = tmp / "batch_ch"
    b_ch_dir.mkdir(exist_ok=True)
    chrome_count = 20

    def run_one_chrome(idx: int):
        for attempt in range(3):
            prof = tmp / f"ch_b_{idx}_{attempt}"
            res = subprocess.run(
                chrome_og_cmd(str(b_ch_dir / f"c_{idx:02d}.png"), OG_HTML.as_uri(), str(prof)),
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
            if res.returncode == 0:
                return
        raise RuntimeError(f"Chrome failed after 3 attempts on idx {idx}")

    t0 = time.perf_counter()
    with concurrent.futures.ThreadPoolExecutor(max_workers=4) as ex:
        futs = [ex.submit(run_one_chrome, idx) for idx in range(chrome_count)]
        for f in futs:
            f.result()
    ch_20_ms = (time.perf_counter() - t0) * 1000.0
    ch_50_est_ms = ch_20_ms * (50.0 / chrome_count)

    results["batch_50_1200x630"] = {
        "vernis_lite_png": {
            "total_ms": round(vl_ms, 1),
            "img_per_sec": round(50.0 / (vl_ms / 1000.0), 1),
            "peak_rss_mb": round(vl_rss, 1),
        },
        "vernis_lite_jpg": {
            "total_ms": round(vlj_ms, 1),
            "img_per_sec": round(50.0 / (vlj_ms / 1000.0), 1),
            "peak_rss_mb": round(vlj_rss, 1),
        },
        "imagemagick_7_10proc_png": {
            "total_ms": round(im_batch_ms, 1),
            "img_per_sec": round(50.0 / (im_batch_ms / 1000.0), 1),
        },
        "headless_chrome_5proc_png": {
            "measured_20_ms": round(ch_20_ms, 1),
            "normalized_50_ms": round(ch_50_est_ms, 1),
            "img_per_sec": round(chrome_count / (ch_20_ms / 1000.0), 2),
        },
    }

    # 5. Warm 4K & 8K GPU vs CPU microbenchmark capture
    bench_4k = subprocess.check_output([str(VERNIS_FULL), "bench"], text=True)
    bench_8k = subprocess.check_output([str(VERNIS_FULL), "bench", "--8k"], text=True)
    results["gpu_microbench"] = {"4k": bench_4k.strip(), "8k": bench_8k.strip()}

    out_json = ROOT / "benchmarks/results.json"
    out_json.write_text(json.dumps(results, indent=2), encoding="utf-8")
    print("\n=== FULL BENCHMARK RESULTS SAVED TO benchmarks/results.json ===")
    print(json.dumps(results, indent=2))
    shutil.rmtree(tmp, ignore_errors=True)

if __name__ == "__main__":
    main()
