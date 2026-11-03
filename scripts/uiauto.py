"""Tiny Windows UI driver for manually smoke-testing the Portyoshka window.

Usage:
    python scripts/uiauto.py rect
    python scripts/uiauto.py click 600 440      # window-relative pixels
    python scripts/uiauto.py key escape
    python scripts/uiauto.py shot screenshots/foo.png
"""

import ctypes
import ctypes.wintypes
import sys
import time

from PIL import ImageGrab

user32 = ctypes.windll.user32
try:
    ctypes.windll.shcore.SetProcessDpiAwareness(2)
except Exception:
    pass

MOUSEEVENTF_LEFTDOWN = 0x0002
MOUSEEVENTF_LEFTUP = 0x0004
KEYEVENTF_KEYUP = 0x0002
TITLE = "Portyoshka"


def find_window() -> int:
    @ctypes.WINFUNCTYPE(ctypes.c_bool, ctypes.wintypes.HWND, ctypes.wintypes.LPARAM)
    def enum_proc(hwnd, _lparam):
        length = user32.GetWindowTextLengthW(hwnd)
        if length == 0:
            return True
        buffer = ctypes.create_unicode_buffer(length + 1)
        user32.GetWindowTextW(hwnd, buffer, length + 1)
        if buffer.value == TITLE and user32.IsWindowVisible(hwnd):
            found.append(hwnd)
        return True

    found: list[int] = []
    user32.EnumWindows(enum_proc, 0)
    if not found:
        raise SystemExit("Portyoshka window not found")
    return found[0]


def window_rect(hwnd: int) -> tuple[int, int, int, int]:
    rect = ctypes.wintypes.RECT()
    user32.GetWindowRect(hwnd, ctypes.byref(rect))
    return rect.left, rect.top, rect.right, rect.bottom


def click(x: int, y: int) -> None:
    hwnd = find_window()
    user32.SetForegroundWindow(hwnd)
    time.sleep(0.2)
    left, top, _, _ = window_rect(hwnd)
    user32.SetCursorPos(left + int(x), top + int(y))
    time.sleep(0.15)
    user32.mouse_event(MOUSEEVENTF_LEFTDOWN, 0, 0, 0, 0)
    time.sleep(0.06)
    user32.mouse_event(MOUSEEVENTF_LEFTUP, 0, 0, 0, 0)


def key(name: str) -> None:
    virtual_keys = {"escape": 0x1B, "return": 0x0D, "tab": 0x09, "space": 0x20}
    vk = virtual_keys[name.lower()]
    user32.SetForegroundWindow(find_window())
    time.sleep(0.15)
    user32.keybd_event(vk, 0, 0, 0)
    time.sleep(0.05)
    user32.keybd_event(vk, 0, KEYEVENTF_KEYUP, 0)


def shot(output: str) -> None:
    hwnd = find_window()
    user32.SetForegroundWindow(hwnd)
    time.sleep(0.6)
    left, top, right, bottom = window_rect(hwnd)
    image = ImageGrab.grab(bbox=(left, top, right, bottom))
    image.save(output)
    print(f"saved {output} ({image.width}x{image.height})")


def main() -> None:
    command = sys.argv[1]
    if command == "click":
        click(int(sys.argv[2]), int(sys.argv[3]))
        print(f"clicked window {sys.argv[2]},{sys.argv[3]}")
    elif command == "key":
        key(sys.argv[2])
        print(f"pressed {sys.argv[2]}")
    elif command == "shot":
        shot(sys.argv[2])
    elif command == "rect":
        hwnd = find_window()
        print(window_rect(hwnd))
    else:
        raise SystemExit(f"unknown command {command}")


if __name__ == "__main__":
    main()
