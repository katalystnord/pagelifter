#!/usr/bin/env python3
"""Print key events from the ScanMax 320's input devices.

Finds every input device whose name contains "Usb Camera" or "Image+",
listens for 20 s (or --seconds N), and prints each key press/release with
the device it came from. Needs read access to /dev/input/event* (root or
the `input` group) until a udev rule exists.

    python3 -I tools/button-probe.py [--grab]   (sudo if no udev rule)
"""
import argparse, fcntl, os, re, select, struct, time

EV_KEY = 0x01
FMT = "llHHi"  # struct input_event on 64-bit: timeval, type, code, value
SIZE = struct.calcsize(FMT)
EVIOCGRAB = 0x40044590  # _IOW('E', 0x90, int)
VALUES = {0: "release", 1: "press", 2: "repeat"}

# Small subset of linux/input-event-codes.h, enough to name likely keys.
KEYS = {
    28: "KEY_ENTER", 57: "KEY_SPACE", 87: "KEY_F11", 88: "KEY_F12",
    99: "KEY_SYSRQ", 114: "KEY_VOLUMEDOWN", 115: "KEY_VOLUMEUP",
    164: "KEY_PLAYPAUSE", 207: "KEY_PLAY", 210: "KEY_PRINT",
    212: "KEY_CAMERA", 528: "KEY_CAMERA_FOCUS", 766: "BTN_TRIGGER_HAPPY"
}


def find_devices():
    text = open("/proc/bus/input/devices").read()
    found = []
    for block in text.strip().split("\n\n"):
        name = re.search(r'N: Name="(.*)"', block)
        ev = re.search(r"H: Handlers=.*?(event\d+)", block)
        if name and ev and re.search(r"Usb Camera|Image\+", name.group(1)):
            found.append((name.group(1), "/dev/input/" + ev.group(1)))
    return found


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--seconds", type=float, default=20)
    ap.add_argument("--grab", action="store_true",
                    help="grab devices exclusively (presses stop reaching other apps)")
    args = ap.parse_args()

    devs = find_devices()
    if not devs:
        print("No ScanMax input devices found.")
        return
    fds = {}
    for name, path in devs:
        try:
            fd = os.open(path, os.O_RDONLY | os.O_NONBLOCK)
            if args.grab:
                fcntl.ioctl(fd, EVIOCGRAB, 1)
            fds[fd] = f"{path} ({name})"
            print(f"listening{' (grabbed)' if args.grab else ''}: {path}  {name}")
        except PermissionError:
            print(f"no permission: {path}  {name}  (run with sudo)")
    if not fds:
        return
    print(f"Press the scan button now (a few times). Listening {args.seconds:.0f} s...")
    end = time.time() + args.seconds
    while (left := end - time.time()) > 0:
        ready, _, _ = select.select(list(fds), [], [], left)
        for fd in ready:
            data = os.read(fd, SIZE * 64)
            for i in range(0, len(data) - SIZE + 1, SIZE):
                _, _, etype, code, value = struct.unpack(FMT, data[i:i + SIZE])
                if etype == EV_KEY:
                    print(f"{fds[fd]}: code {code} {KEYS.get(code, '?')} {VALUES.get(value, value)}")
    print("done.")


if __name__ == "__main__":
    main()
