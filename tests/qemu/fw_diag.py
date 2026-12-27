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
    print(subprocess.run("lscpu | grep -E 'Model name|Hypervisor|^CPU.s.|Vendor'; nproc; uname -r; qemu-system-x86_64 --version | head -1; cat /sys/module/kvm*/parameters/nested; cat /sys/hypervisor/uuid /sys/class/dmi/id/sys_vendor 2>/dev/null", shell=True, capture_output=True, text=True).stdout, flush=True)
    with tempfile.TemporaryDirectory() as t:
        tmp = Path(t); folder = tmp / "stick"; folder.mkdir()
        build_folder(folder, {})
        image = tmp / "stick.img"; write_image(folder, image)
        steps(image, tmp)



def shell(command):
    return subprocess.run(command, shell=True, capture_output=True, text=True).stdout.strip()


def hang(image, tmp, starts):
    """Says what QEMU's threads wait for while a read hangs."""
    seen = 0
    for _ in range(starts):
        args = before(qemu.command(image, tmp, 512, 4, ("kvm",))) + ["-display", "none", "-serial", "stdio", "-monitor", "none"]
        process = subprocess.Popen(args, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        text = []
        def read():
            while chunk := process.stdout.read1(4096):
                text.append(chunk.decode("latin-1"))
        thread = threading.Thread(target=read, daemon=True); thread.start()
        begin = time.monotonic()
        while time.monotonic() - begin < 3.5 and qemu.LOADED not in "".join(text): time.sleep(0.02)
        if qemu.LOADED not in "".join(text):
            seen += 1
            pid = process.pid
            print("HANG", seen, shell(f"ls -l /proc/{pid}/fd | grep -c io_uring"), "io_uring files", flush=True)
            for _ in range(12):
                print("MAIN", shell(f"sudo cat /proc/{pid}/task/{pid}/syscall | cut -c1-60; sudo cat /proc/{pid}/task/{pid}/stack | head -4 | tr '\n' ' '; grep ctxt /proc/{pid}/task/{pid}/status | tr '\n' ' '").replace("\n", " | "), flush=True)
                time.sleep(0.1)
            for item in os.listdir(f"/proc/{pid}/fdinfo"):
                info = shell(f"sudo cat /proc/{pid}/fdinfo/{item}")
                if "eventfd-count" in info and "eventfd-count:                0" not in info:
                    print("WAKEUP not collected", item, " ".join(info.split()), flush=True)
            for tid in sorted(os.listdir(f"/proc/{pid}/task")):
                print("THREAD", shell(f"cat /proc/{pid}/task/{tid}/comm; sudo cat /proc/{pid}/task/{tid}/syscall | cut -c1-40; sudo head -2 /proc/{pid}/task/{tid}/stack").replace("\n", " | "), flush=True)
            for item in shell(f"ls /proc/{pid}/fdinfo").split():
                if "io_uring" in shell(f"readlink /proc/{pid}/fd/{item}"):
                    print("URING", shell(f"sudo cat /proc/{pid}/fdinfo/{item}")[:1500], flush=True)
        process.kill(); process.wait(); thread.join()
        if seen == 3: return


def before(args):
    return args[args.index(qemu.find_qemu()):]


def steps(image, tmp):
    os.environ["EVOLOS_ACCEL"] = "kvm"
    again = 0
    for _ in range(100):
        guest = qemu.Guest(image, tmp, 512)
        guest.expect(qemu.LOADED, 70)
        again += guest.starts - 1
        guest.stop()
    print("GUEST", again, "restarts in 100 tests", flush=True)


main()
