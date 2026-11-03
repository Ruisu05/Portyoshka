"""Captures the running Portyoshka window to a PNG (Windows).

Used to verify UI work without a full screenshot pipeline:

    python scripts/screenshot.py screenshots/library-verify.png
"""

import ctypes
import ctypes.wintypes
import sys
import time

from PIL import ImageGrab

user32 = ctypes.windll.user32


def find_portyoshka_window() -> int | None:
    found: list[int] = []

    @ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.wintypes.HWND, ctypes.wintypes.LPARAM)
    def enum_proc(hwnd, _lparam):
        length = user32.GetWindowTextLengthW(hwnd)
        if length == 0:
            return True
        buffer = ctypes.create_unicode_buffer(length + 1)
        user32.GetWindowTextW(hwnd, buffer, length + 1)
        if "Portyoshka" in buffer.value and user32.IsWindowVisible(hwnd):
            found.append(hwnd)
        return True

    user32.EnumWindows(enum_proc, 0)
    return found[0] if found else None


def main() -> None:
    output = sys.argv[1] if len(sys.argv) > 1 else "screenshots/library-verify.png"

    # Per-monitor DPI awareness so GetWindowRect returns physical pixels.
    try:
        ctypes.windll.shcore.SetProcessDpiAwareness(2)
    except Exception:
        pass

    deadline = time.time() + 30
    hwnd = None
    while time.time() < deadline:
        hwnd = find_portyoshka_window()
        if hwnd:
            break
        time.sleep(0.5)
    if not hwnd:
        raise SystemExit("Portyoshka window not found")

    user32.SetForegroundWindow(hwnd)
    time.sleep(0.8)

    rect = ctypes.wintypes.RECT()
    user32.GetWindowRect(hwnd, ctypes.byref(rect))
    image = ImageGrab.grab(bbox=(rect.left, rect.top, rect.right, rect.bottom))
    image.save(output)
    print(f"saved {output} ({image.width}x{image.height})")


if __name__ == "__main__":
    main()
