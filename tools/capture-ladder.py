#!/usr/bin/env python3
"""Capture the same static scene at every MJPEG size and compare real detail.

Answers: is 6528x4896 native or upscaled, which capture size carries the
most real detail, and how hard does the camera compress (JPEG quality
estimated from the quantisation tables)?

    python3 -I tools/capture-ladder.py OUTDIR [--device /dev/videoN]

The scene must not move during the run (~1 min). Needs ffmpeg, numpy,
opencv-python, Pillow.
"""
import argparse, glob, json, os, subprocess, sys, time
import numpy as np
import cv2
from PIL import Image

SIZES = [(6528, 4896), (5104, 3828), (4608, 3456), (4168, 3126), (4000, 3000),
         (3648, 2736), (3264, 2448), (2592, 1944), (2048, 1536), (1600, 1200)]
# Standard IJG luminance table at quality 50, for quality estimation.
STD_LUMA = np.array([16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55,
                     14, 13, 16, 24, 40, 57, 69, 56, 14, 17, 22, 29, 51, 87, 80, 62,
                     18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113, 92,
                     49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99], float)


def find_scanner():
    for d in sorted(glob.glob("/sys/class/video4linux/video*")):
        try:
            name = open(d + "/name").read().strip()
        except OSError:
            continue
        idx = int(open(d + "/index").read()) if os.path.exists(d + "/index") else 0
        if "Scanner" in name and idx == 0:
            return "/dev/" + os.path.basename(d)
    return None


def grab(dev, w, h, out, skip=12, focus=None):
    """Grab one frame. The lens resets on every stream start and only obeys
    focus commands while streaming, so with `focus` set we turn AF off and
    set the focus ~0.8 s after the stream has started (see RESEARCH.md)."""
    cmd = ["ffmpeg", "-hide_banner", "-loglevel", "error", "-f", "v4l2",
           "-input_format", "mjpeg", "-video_size", f"{w}x{h}", "-i", dev,
           "-frames:v", str(skip + 1), "-c:v", "copy",  # camera's own JPEG, untouched
           "-f", "image2", "-update", "1", "-y", out]  # keep the last frame (AE settled)
    if focus is None:
        subprocess.run(cmd, check=True)
        return
    subprocess.run(["v4l2-ctl", "-d", dev, "-c", "focus_automatic_continuous=0"], check=True)
    p = subprocess.Popen(cmd)
    time.sleep(0.8)
    subprocess.run(["v4l2-ctl", "-d", dev, "-c", f"focus_absolute={focus + 1}"], check=True)
    subprocess.run(["v4l2-ctl", "-d", dev, "-c", f"focus_absolute={focus}"], check=True)
    if p.wait():
        raise subprocess.CalledProcessError(p.returncode, cmd)


def jpeg_quality(path):
    q = Image.open(path).quantization
    luma = np.array(q[0], float)
    # IJG scaling: scale = 5000/Q (Q<50) or 200-2Q (Q>=50)
    scale = np.median(luma / STD_LUMA) * 100
    return round(5000 / scale if scale > 100 else (200 - scale) / 2, 1)


def detail_spectrum(gray):
    """Radially averaged power spectrum, frequency in cycles/pixel of THIS image."""
    g = gray.astype(np.float32)
    g -= g.mean()
    win = np.outer(np.hanning(g.shape[0]), np.hanning(g.shape[1])).astype(np.float32)
    f = np.abs(np.fft.rfft2(g * win)) ** 2
    fy = np.fft.fftfreq(g.shape[0])[:, None]
    fx = np.fft.rfftfreq(g.shape[1])[None, :]
    r = np.sqrt(fx ** 2 + fy ** 2)
    bins = np.linspace(0, 0.5, 51)
    idx = np.digitize(r.ravel(), bins)
    p = np.bincount(idx, weights=f.ravel(), minlength=len(bins) + 1)[1:len(bins)]
    n = np.bincount(idx, minlength=len(bins) + 1)[1:len(bins)]
    return bins[:-1], p / np.maximum(n, 1)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("outdir")
    ap.add_argument("--device")
    ap.add_argument("--crop", type=float, default=0.30,
                    help="centre crop fraction analysed (default 0.30)")
    ap.add_argument("--roi", help="analyse x0,y0,x1,y1 as frame fractions instead")
    ap.add_argument("--focus", type=int, help="manual focus_absolute (AF off)")
    a = ap.parse_args()
    dev = a.device or find_scanner()
    if not dev:
        sys.exit("ScanMax not found")
    os.makedirs(a.outdir, exist_ok=True)
    rows = []
    ref = None
    for w, h in SIZES:
        path = os.path.join(a.outdir, f"cap_{w}x{h}.jpg")
        grab(dev, w, h, path, focus=a.focus)
        img = cv2.imread(path, cv2.IMREAD_GRAYSCALE)
        # same physical region: centre crop as a fraction of the frame
        if a.roi:
            fx0, fy0, fx1, fy1 = map(float, a.roi.split(","))
            crop = img[int(h * fy0):int(h * fy1), int(w * fx0):int(w * fx1)]
        else:
            cw, ch = int(w * a.crop), int(h * a.crop)
            x0, y0 = (w - cw) // 2, (h - ch) // 2
            crop = img[y0:y0 + ch, x0:x0 + cw]
        # Resample every crop to the 6528-wide crop size so detail is comparable
        # in physical units: energy above a smaller capture's Nyquist cannot exist
        # in it; if the 6528 capture has no more of it, 6528 is upscaled.
        if ref is None:
            ref = crop.shape[::-1]
        up = cv2.resize(crop, ref, interpolation=cv2.INTER_CUBIC)
        freqs, spec = detail_spectrum(up)
        hi = spec[(freqs >= 0.15) & (freqs < 0.25)].mean()
        mid = spec[(freqs >= 0.05) & (freqs < 0.10)].mean()
        lap = cv2.Laplacian(up, cv2.CV_64F).var()
        rows.append(dict(size=f"{w}x{h}", bytes=os.path.getsize(path),
                         jpeg_q=jpeg_quality(path), mean=round(float(img.mean()), 1),
                         lap_var=round(float(lap), 1), hi_over_mid=float(hi / mid)))
        print(f"{w}x{h}: {rows[-1]}", flush=True)
    base = rows[0]["hi_over_mid"]
    for r in rows:
        r["hi_rel_to_6528"] = round(r["hi_over_mid"] / base, 3)
        r["hi_over_mid"] = f"{r['hi_over_mid']:.3e}"
    json.dump(rows, open(os.path.join(a.outdir, "ladder.json"), "w"), indent=1)
    print("\nsize        bytes      Q   mean  lapvar   hi-freq rel 6528")
    for r in rows:
        print(f"{r['size']:<11}{r['bytes']:>9} {r['jpeg_q']:>5} {r['mean']:>6} "
              f"{r['lap_var']:>7}   {r['hi_rel_to_6528']}")


if __name__ == "__main__":
    main()
