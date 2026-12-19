"""Small X11/EWMH helper used to focus visible benchmark windows on Xwayland."""

from __future__ import annotations

import ctypes
import ctypes.util
import time
from typing import Any


Display = ctypes.c_void_p
Window = ctypes.c_ulong
Atom = ctypes.c_ulong


class _ClientData(ctypes.Union):
    _fields_ = [("longs", ctypes.c_long * 5), ("bytes", ctypes.c_char * 20)]


class _ClientMessage(ctypes.Structure):
    _fields_ = [
        ("type", ctypes.c_int),
        ("serial", ctypes.c_ulong),
        ("send_event", ctypes.c_int),
        ("display", Display),
        ("window", Window),
        ("message_type", Atom),
        ("format", ctypes.c_int),
        ("data", _ClientData),
    ]


class _XEvent(ctypes.Union):
    _fields_ = [("xclient", _ClientMessage), ("pad", ctypes.c_long * 24)]


def _load_x11() -> Any:
    library = ctypes.util.find_library("X11")
    if library is None:
        raise RuntimeError("libX11 is unavailable")
    x11 = ctypes.CDLL(library)
    x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
    x11.XOpenDisplay.restype = Display
    x11.XCloseDisplay.argtypes = [Display]
    x11.XDefaultRootWindow.argtypes = [Display]
    x11.XDefaultRootWindow.restype = Window
    x11.XInternAtom.argtypes = [Display, ctypes.c_char_p, ctypes.c_int]
    x11.XInternAtom.restype = Atom
    x11.XGetWindowProperty.argtypes = [
        Display, Window, Atom, ctypes.c_long, ctypes.c_long, ctypes.c_int, Atom,
        ctypes.POINTER(Atom), ctypes.POINTER(ctypes.c_int),
        ctypes.POINTER(ctypes.c_ulong), ctypes.POINTER(ctypes.c_ulong),
        ctypes.POINTER(ctypes.POINTER(ctypes.c_ubyte)),
    ]
    x11.XGetWindowProperty.restype = ctypes.c_int
    x11.XFree.argtypes = [ctypes.c_void_p]
    x11.XFlush.argtypes = [Display]
    x11.XSendEvent.argtypes = [Display, Window, ctypes.c_int, ctypes.c_long, ctypes.POINTER(_XEvent)]
    x11.XSendEvent.restype = ctypes.c_int
    return x11


def _intern(x11: Any, display: Display, name: str) -> Atom:
    return x11.XInternAtom(display, name.encode("ascii"), 0)


def _property(x11: Any, display: Display, window: Window, name: str,
              expected_type: Atom = 0) -> tuple[int, list[int] | bytes]:
    actual_type = Atom()
    actual_format = ctypes.c_int()
    item_count = ctypes.c_ulong()
    bytes_after = ctypes.c_ulong()
    data = ctypes.POINTER(ctypes.c_ubyte)()
    status = x11.XGetWindowProperty(
        display, window, _intern(x11, display, name), 0, 4096, 0, expected_type,
        ctypes.byref(actual_type), ctypes.byref(actual_format), ctypes.byref(item_count),
        ctypes.byref(bytes_after), ctypes.byref(data),
    )
    if status != 0 or not data:
        return actual_format.value, b""
    try:
        if actual_format.value == 32:
            values = ctypes.cast(data, ctypes.POINTER(ctypes.c_ulong))
            return actual_format.value, [int(values[i]) for i in range(item_count.value)]
        return actual_format.value, ctypes.string_at(data, item_count.value)
    finally:
        x11.XFree(data)


def _find_window(x11: Any, display: Display, root: Window, title: str,
                 process_id: int) -> int | None:
    window_type = _intern(x11, display, "WINDOW")
    _, clients = _property(x11, display, root, "_NET_CLIENT_LIST_STACKING", window_type)
    if not isinstance(clients, list):
        return None
    for window in reversed(clients):
        _, pids = _property(x11, display, window, "_NET_WM_PID", _intern(x11, display, "CARDINAL"))
        if not isinstance(pids, list) or not pids or pids[0] != process_id:
            continue
        _, raw_title = _property(
            x11, display, window, "_NET_WM_NAME", _intern(x11, display, "UTF8_STRING"))
        if isinstance(raw_title, bytes) and title == raw_title.rstrip(b"\0").decode("utf-8", errors="replace"):
            return window
    return None


def activate_window(title: str, process_id: int, timeout: float = 3.5) -> dict[str, Any]:
    """Ask the active X11 window manager to focus the exact client process window."""
    if not title or process_id <= 0 or timeout <= 0:
        raise ValueError("window title, positive process id and timeout are required")
    x11 = _load_x11()
    display = x11.XOpenDisplay(None)
    if not display:
        raise RuntimeError("cannot open the configured X11 display")
    try:
        root = x11.XDefaultRootWindow(display)
        deadline = time.monotonic() + timeout
        target = None
        while time.monotonic() < deadline:
            target = _find_window(x11, display, root, title, process_id)
            if target is not None:
                break
            time.sleep(0.025)
        if target is None:
            raise TimeoutError(f"no X11 window titled {title!r} for process {process_id}")

        active_atom = _intern(x11, display, "_NET_ACTIVE_WINDOW")
        event = _XEvent()
        event.xclient.type = 33  # ClientMessage
        event.xclient.send_event = 1
        event.xclient.display = display
        event.xclient.window = target
        event.xclient.message_type = active_atom
        event.xclient.format = 32
        event.xclient.data.longs[0] = 1  # Application activation request
        event.xclient.data.longs[1] = 0  # CurrentTime: preserve normal WM policy
        event_mask = (1 << 20) | (1 << 19)  # SubstructureRedirect | SubstructureNotify
        if not x11.XSendEvent(display, root, 0, event_mask, ctypes.byref(event)):
            raise RuntimeError("X11 server rejected the activation request")
        x11.XFlush(display)
        time.sleep(0.1)
        _, active = _property(x11, display, root, "_NET_ACTIVE_WINDOW", _intern(x11, display, "WINDOW"))
        active_window = hex(active[0]) if isinstance(active, list) and active else None
        return {"status": "requested", "window_id": hex(target), "process_id": process_id,
                "method": "EWMH _NET_ACTIVE_WINDOW", "window_manager_active_window": active_window,
                "window_manager_confirmed": active_window == hex(target)}
    finally:
        x11.XCloseDisplay(display)
