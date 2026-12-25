#!/usr/bin/env python3
"""Types words into the window with real key events: type.py COUNT. The window has to run under X11."""

import ctypes
import random
import sys
import time

KEYS = [38, 56, 54, 40, 65, 41, 42, 43, 31, 65, 45, 46]
PRESS, RELEASE = 2, 3

x11 = ctypes.CDLL("libX11.so.6")
pointer, number = ctypes.c_void_p, ctypes.c_ulong


class Key(ctypes.Structure):
    _fields_ = [("type", ctypes.c_int), ("serial", number), ("sent", ctypes.c_int), ("display", pointer)]
    _fields_ += [(name, number) for name in ("window", "root", "child", "time")]
    _fields_ += [(name, ctypes.c_int) for name in ("x", "y", "x_root", "y_root", "state", "code", "same_screen")]


class Event(ctypes.Union):
    _fields_ = [("key", Key), ("size", ctypes.c_long * 24)]


class Hint(ctypes.Structure):
    _fields_ = [("name", ctypes.c_char_p), ("group", ctypes.c_char_p)]


x11.XOpenDisplay.restype = pointer
x11.XDefaultRootWindow.argtypes = [pointer]
x11.XDefaultRootWindow.restype = number
x11.XFlush.argtypes = [pointer]
x11.XGetClassHint.argtypes = [pointer, number, pointer]
x11.XQueryTree.argtypes = [pointer, number] + [pointer] * 4
x11.XSendEvent.argtypes = [pointer, number, ctypes.c_int, ctypes.c_long, pointer]


def find(display, window):
    hint = Hint()
    if x11.XGetClassHint(display, window, ctypes.byref(hint)) and hint.group == b"knockon":
        return window
    root, parent, count = number(), number(), ctypes.c_uint()
    children = ctypes.POINTER(number)()
    x11.XQueryTree(display, window, *map(ctypes.byref, (root, parent, children, count)))
    found = (find(display, children[index]) for index in range(count.value))
    return next(filter(None, found), None)


def main():
    display = x11.XOpenDisplay(None)
    root = x11.XDefaultRootWindow(display)
    window = find(display, root)
    if not window:
        sys.exit("no window of knockon is open")
    for index in range(int(sys.argv[1])):
        for kind in (PRESS, RELEASE):
            event = Event()
            event.key = Key(type=kind, sent=1, display=display, window=window, root=root, same_screen=1)
            event.key.code = KEYS[index % len(KEYS)]
            event.key.time = int(time.monotonic() * 1000) & 0xFFFFFFFF
            x11.XSendEvent(display, window, 1, 1 << (kind - 2), ctypes.byref(event))
            x11.XFlush(display)
            time.sleep(0.004)
        # Nobody types on the beat of the screen.
        time.sleep(random.uniform(0.015, 0.045))


main()
