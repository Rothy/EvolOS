"""Starts only the firmware, many times."""
import os, shutil, subprocess, sys, tempfile, threading, time
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "tools"))
import qemu
from build import build_folder
from fat32 import write_image

OUT = Path("fw-out"); OUT.mkdir(exist_ok=True)
TRACES = ["usb_xhci_*", "usb_msd_*", "scsi_req_*", "usb_packet_*", "usb_port_*"]


def once(image, tmp, change, trace=None, debug=None, limit=70.0):
    args = change(qemu.command(image, tmp, 512, 4, ("kvm",)))
    args += ["-display", "none", "-serial", "stdio", "-monitor", "none"]
    if trace:
        args += ["-D", str(trace), "-msg", "timestamp=on"]
        for name in TRACES:
            args += ["-trace", name]
    if debug:
        args += ["-debugcon", f"file:{debug}", "-global", "isa-debugcon.iobase=0x402"]
    begin = time.monotonic()
    process = subprocess.Popen(args, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    text = []
    def read():
        while chunk := process.stdout.read1(4096):
            text.append(chunk.decode("latin-1"))
    thread = threading.Thread(target=read, daemon=True); thread.start()
    result = "timeout"
    while time.monotonic() - begin < limit:
        now = "".join(text)
        if qemu.UNREAD in now: result = "unread"; break
        if qemu.LOADED in now: result = "ok"; break
        if process.poll() is not None: result = "ended"; break
        time.sleep(0.02)
    took = time.monotonic() - begin
    process.kill(); process.wait(); thread.join()
    if result not in ("ok", "timeout", "unread"): print("".join(text)[-600:])
    return result, took


def rate(name, image, tmp, change, count, limit=12.0):
    results = [once(image, tmp, change, limit=limit) for _ in range(count)]
    good = sorted(t for r, t in results if r == "ok")
    bad = [r for r, _ in results if r != "ok"]
    print(f"RATE {name}: {len(bad)} of {count} failed, good starts took {good[0]:.1f} to {good[-1]:.1f} s" if good else f"RATE {name}: all failed {bad[:3]}", flush=True)


def main():
    print(subprocess.run("lscpu | grep -E 'Model name|Hypervisor|^CPU\(s\)|Vendor'; nproc; uname -r; qemu-system-x86_64 --version | head -1; cat /sys/module/kvm*/parameters/nested; cat /sys/hypervisor/uuid /sys/class/dmi/id/sys_vendor 2>/dev/null", shell=True, capture_output=True, text=True).stdout, flush=True)
    with tempfile.TemporaryDirectory() as t:
        tmp = Path(t); folder = tmp / "stick"; folder.mkdir()
        build_folder(folder, {})
        image = tmp / "stick.img"; write_image(folder, image)
        steps(image, tmp)


def steps(image, tmp):
    same = lambda a: a
    rate("as in the tests", image, tmp, same, 80)
    bad = good = 0
    for i in range(60):
        trace, debug = OUT / "now.log", OUT / "now.dbg"
        for f in (trace, debug): f.unlink(missing_ok=True)
        result, took = once(image, tmp, same, trace, debug)
        print("traced", i, result, f"{took:.1f}", flush=True)
        keep = f"{result}-{i}"
        if (result == "ok" and good < 2) or (result != "ok" and bad < 4):
            trace.rename(OUT / f"{keep}.log")
            if debug.exists(): debug.rename(OUT / f"{keep}.dbg")
            if result == "ok": good += 1
            else: bad += 1
        if bad >= 4: break


main()
