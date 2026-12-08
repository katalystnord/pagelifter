#!/usr/bin/env python3
"""Read-only survey of the ScanMax's UVC extension unit (unit 2, 13 controls).

Only GET requests (GET_LEN, GET_INFO, GET_CUR/MIN/MAX/RES/DEF) via the
uvcvideo UVCIOC_CTRL_QUERY ioctl — never SET_CUR. Safe to run while nothing
else streams.

    python3 -I tools/xu-probe.py [--device /dev/videoN] [--unit 2] [--repeat N]
"""
import argparse, array, fcntl, glob, os, struct, sys, time

UVCIOC_CTRL_QUERY = 0xC0107521  # _IOWR('u', 0x21, struct uvc_xu_control_query)
GET = {"CUR": 0x81, "MIN": 0x82, "MAX": 0x83, "RES": 0x84, "DEF": 0x87}
GET_LEN, GET_INFO = 0x85, 0x86


def find_scanner():
    for d in sorted(glob.glob("/sys/class/video4linux/video*")):
        try:
            name = open(d + "/name").read().strip()
            idx = int(open(d + "/index").read())
        except OSError:
            continue
        if "Scanner" in name and idx == 0:
            return "/dev/" + os.path.basename(d)
    return None


def query(fd, unit, sel, req, size):
    buf = array.array("B", bytes(size))
    addr, _ = buf.buffer_info()
    q = struct.pack("BBBxHxxQ", unit, sel, req, size, addr)
    try:
        fcntl.ioctl(fd, UVCIOC_CTRL_QUERY, bytearray(q))
    except OSError as e:
        return None, e.strerror
    return bytes(buf), None


def info_str(b):
    bits = ["GET", "SET", "disabled-by-auto", "autoupdate", "async", "disabled-by-incompat"]
    return ",".join(n for i, n in enumerate(bits) if b & (1 << i)) or "-"


def show(b):
    if b is None:
        return "-"
    if len(b) in (1, 2, 4):
        return f"{int.from_bytes(b, 'little')} [{b.hex()}]"
    return b.hex()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--device")
    ap.add_argument("--unit", type=int, default=2)
    ap.add_argument("--repeat", type=int, default=1,
                    help="read GET_CUR N times, 0.5 s apart (spot changing values)")
    a = ap.parse_args()
    dev = a.device or find_scanner()
    if not dev:
        sys.exit("ScanMax not found")
    fd = os.open(dev, os.O_RDWR)
    print(f"# {dev} unit {a.unit} — read-only")
    for sel in range(1, 33):
        lb, err = query(fd, a.unit, sel, GET_LEN, 2)
        if lb is None:
            if sel <= 16:
                print(f"sel {sel:2d}: GET_LEN failed ({err})")
            continue
        n = int.from_bytes(lb, "little")
        ib, _ = query(fd, a.unit, sel, GET_INFO, 1)
        line = f"sel {sel:2d}: len {n:3d}  info {info_str(ib[0]) if ib else '?'}"
        print(line)
        if n == 0 or n > 512:
            continue
        for k, req in GET.items():
            b, err = query(fd, a.unit, sel, req, n)
            print(f"        {k}: {show(b) if b is not None else 'ERR ' + err}")
        for i in range(1, a.repeat):
            time.sleep(0.5)
            b, _ = query(fd, a.unit, sel, GET["CUR"], n)
            print(f"        CUR#{i + 1}: {show(b)}")
    os.close(fd)


if __name__ == "__main__":
    main()
