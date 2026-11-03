"""Measure Tauri app startup timeline (dev-only helper, not shipped)."""
import ctypes
import ctypes.wintypes
import os
import subprocess
import sys
import time

from PIL import ImageGrab

user32 = ctypes.windll.user32
try:
    ctypes.windll.shcore.SetProcessDpiAwareness(2)
except Exception:
    pass


def find_window_for_pid(pid):
    found = []

    @ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.wintypes.HWND, ctypes.wintypes.LPARAM)
    def callback(hwnd, _lparam):
        if not user32.IsWindowVisible(hwnd):
            return True
        owner = ctypes.wintypes.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        if owner.value != pid:
            return True
        length = user32.GetWindowTextLengthW(hwnd)
        if not length:
            return True
        buffer = ctypes.create_unicode_buffer(length + 1)
        user32.GetWindowTextW(hwnd, buffer, length + 1)
        rect = ctypes.wintypes.RECT()
        user32.GetWindowRect(hwnd, ctypes.byref(rect))
        if buffer.value == "Portyoshka" and rect.right - rect.left > 500:
            found.append(hwnd)
        return True

    user32.EnumWindows(callback, 0)
    return found[0] if found else None


def content_ratio(image):
    small = image.convert("L").resize((80, 50))
    pixels = list(small.getdata())
    return sum(1 for value in pixels if value > 25) / len(pixels)


def main():
    exe = sys.argv[1] if len(sys.argv) > 1 else r"src-tauri\target\release\portyoshka.exe"
    out = os.environ["TEMP"]
    t0 = time.perf_counter()
    process = subprocess.Popen([exe])
    hwnd = None
    while time.perf_counter() - t0 < 15:
        hwnd = find_window_for_pid(process.pid)
        if hwnd:
            break
        time.sleep(0.02)
    if not hwnd:
        print("window never appeared")
        process.kill()
        return
    window_time = time.perf_counter() - t0
    print(f"window {window_time * 1000:.0f} ms (pid {process.pid})")
    for target in [0.1, 0.2, 0.3, 0.45, 0.6, 0.8, 1.0, 1.5, 2.0, 3.0]:
        while time.perf_counter() - t0 < window_time + target:
            time.sleep(0.005)
        rect = ctypes.wintypes.RECT()
        user32.GetWindowRect(hwnd, ctypes.byref(rect))
        image = ImageGrab.grab(bbox=(rect.left, rect.top, rect.right, rect.bottom))
        path = os.path.join(out, f"paint-{int(target * 1000)}.png")
        image.save(path)
        print(f"+{target * 1000:4.0f} ms: content={content_ratio(image) * 100:.0f}%")
    print("done (app left running)")


if __name__ == "__main__":
    main()
