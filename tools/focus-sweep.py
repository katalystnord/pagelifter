#!/usr/bin/env python3
"""Sweep manual focus on the ScanMax and measure sharpness at each step.

The lens resets on every stream start and only obeys focus commands while a
stream runs (RESEARCH.md, Focus). So: one continuous stream; AF off; for each
focus value set it (twice: N+1 then N), let it settle, and score the frames
captured after it (Tenengrad on the bright page region, so the black mat
doesn't dilute it). Restores autofocus at the end unless --keep-manual.

    python3 -I tools/focus-sweep.py OUTDIR [--start 0 --stop 1023 --step 100]
                                          [--size 6528x4896] [--device /dev/videoN]

Needs ffmpeg, v4l2-ctl (v4l-utils), numpy, opencv-python.
"""
import argparse, glob, json, os, shutil, subprocess, sys, time
import numpy as np
import cv2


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


def ctl(dev, **kv):
    s = ",".join(f"{k}={v}" for k, v in kv.items())
    subprocess.run(["v4l2-ctl", "-d", dev, "-c", s], check=True)


def sharpness(path):
    g = cv2.imread(path, cv2.IMREAD_GRAYSCALE)
    g = cv2.resize(g, (g.shape[1] // 2, g.shape[0] // 2), interpolation=cv2.INTER_AREA)
    gx = cv2.Sobel(g, cv2.CV_32F, 1, 0)
    gy = cv2.Sobel(g, cv2.CV_32F, 0, 1)
    ten = gx * gx + gy * gy
    page = cv2.erode((g > 90).astype(np.uint8), np.ones((25, 25), np.uint8)) > 0
    return float(ten[page].mean()) if page.any() else float(ten.mean())


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("outdir")
    ap.add_argument("--device")
    ap.add_argument("--size", default="6528x4896")
    ap.add_argument("--start", type=int, default=0)
    ap.add_argument("--stop", type=int, default=1023)
    ap.add_argument("--step", type=int, default=100)
    ap.add_argument("--settle", type=float, default=1.0, help="s to wait after setting focus")
    ap.add_argument("--measure", type=float, default=1.2, help="s of frames to score")
    ap.add_argument("--keep-manual", action="store_true")
    a = ap.parse_args()
    dev = a.device or find_scanner()
    if not dev:
        sys.exit("ScanMax not found")
    os.makedirs(a.outdir, exist_ok=True)
    rows = []
    tmp = os.path.join(a.outdir, "stream")
    shutil.rmtree(tmp, ignore_errors=True)
    os.makedirs(tmp)
    frames = lambda: sorted(glob.glob(os.path.join(tmp, "f_*.jpg")))
    ctl(dev, focus_automatic_continuous=0)
    ff = subprocess.Popen(["ffmpeg", "-hide_banner", "-loglevel", "error", "-f", "v4l2",
                           "-input_format", "mjpeg", "-video_size", a.size, "-i", dev,
                           "-c:v", "copy", "-f", "image2", os.path.join(tmp, "f_%05d.jpg")])
    try:
        time.sleep(1.0)
        for f in range(a.start, a.stop + 1, a.step):
            ctl(dev, focus_absolute=min(f + 1, 1023))
            ctl(dev, focus_absolute=f)
            time.sleep(a.settle)
            n0 = len(frames())
            time.sleep(a.measure)
            got = frames()[n0:-1]  # last file may still be being written
            sc = [sharpness(p) for p in got]
            if got:
                shutil.copy(got[-1], os.path.join(a.outdir, f"focus_{f:04d}.jpg"))
            rows.append(dict(focus=f, frames=len(got),
                             sharpness=round(float(np.median(sc)), 1) if sc else None))
            print(rows[-1], flush=True)
    finally:
        ff.terminate()
        ff.wait()
        shutil.rmtree(tmp, ignore_errors=True)
        if not a.keep_manual:
            ctl(dev, focus_automatic_continuous=1)
    json.dump(rows, open(os.path.join(a.outdir, "focus.json"), "w"), indent=1)
    best = max((r for r in rows if r["sharpness"] is not None), key=lambda r: r["sharpness"])
    print(f"\nbest focus_absolute={best['focus']} sharpness={best['sharpness']}")


if __name__ == "__main__":
    main()
