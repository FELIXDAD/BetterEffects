"""Read-only Windows display probes for transmit_dual.py. All coordinates are physical."""

import ctypes as C
from contextlib import ExitStack, contextmanager
import struct
import time
from uuid import UUID

U = C.windll.user32
P, N, ref = C.c_void_p, C.c_uint, C.byref


def displays():
    """Match the editor's target selection, HDR detection and Windows SDR white reference."""
    count, modes = N(), N()
    if U.GetDisplayConfigBufferSizes(2, ref(count), ref(modes)):
        raise RuntimeError("no active display paths")
    paths = (C.c_char * (72 * count.value))()
    buffers = (C.c_char * (64 * modes.value))()
    if U.QueryDisplayConfig(2, ref(count), paths, ref(modes), buffers, None):
        raise RuntimeError("cannot query display paths")
    found = []
    for i in range(count.value):
        # DISPLAYCONFIG_PATH_INFO: 20-byte source, 48-byte target, flags.
        path = paths.raw[i * 72:(i + 1) * 72]

        def info(kind, size, offset=20):
            buf = C.create_string_buffer(size)
            struct.pack_into("<II12s", buf, 0, kind, size, path[offset:offset + 12])
            if not U.DisplayConfigGetDeviceInfo(buf):
                return buf.raw[20:]

        source = info(1, 84, 0)
        if not source:
            raise RuntimeError("unknown display source")
        name = source.decode("utf-16-le").split("\0")[0]
        device = C.create_string_buffer(840)  # DISPLAY_DEVICEW
        struct.pack_into("<I", device, 0, len(device))
        U.EnumDisplayDevicesW(name, 0, device, 1)
        key = device.raw[328:584].decode("utf-16-le").split("\0")[0] or name
        mode = C.create_string_buffer(220)  # DEVMODEW, ENUM_CURRENT_SETTINGS
        struct.pack_into("<H", mode, 68, len(mode))
        if not U.EnumDisplaySettingsW(name, -1, mode):
            raise RuntimeError("missing display mode")
        x, y = struct.unpack_from("<ii", mode, 76)
        w, h = struct.unpack_from("<II", mode, 172)
        num, den = struct.unpack_from("<II", path, 48)
        hdr = bits = white = None
        color = info(15, 36)
        if color:
            bits, active = struct.unpack_from("<II", color, 8)
            hdr = active == 2
        elif (color := info(9, 32)):
            flags, _, bits = struct.unpack("<III", color)
            hdr = flags & 6 == 2
        if hdr and (level := info(11, 24)):
            white = struct.unpack("<I", level)[0] * 0.08
        found.append(dict(name=name, key=key, rect=(x, y, x + w, y + h),
                          hz=num / den if den else None, hdr=hdr, bits=bits, sdr_white_nits=white))
    return sorted(found, key=lambda screen: screen["rect"])


# COM slots include IUnknown. Check every HRESULT and release in reverse ownership order.
def method(obj, index, *args, result=C.c_long):
    address = C.cast(obj, C.POINTER(C.POINTER(P)))[0][index]
    return C.WINFUNCTYPE(result, P, *args)(address)


def check(hr):
    if hr < 0:
        raise OSError(f"DXGI operation returned 0x{hr & 0xffffffff:08x}")


def owned(stack):
    obj = P()

    def release():
        if obj.value:
            method(obj, 2, result=N)(obj)

    stack.callback(release)
    return obj


def query(stack, obj, iid):
    out = owned(stack)
    check(method(obj, 0, P, P)(obj, UUID(iid).bytes_le, ref(out)))
    return out


def enumerate_com(stack, obj, slot):
    i = 0
    while True:
        item = owned(stack)
        hr = method(obj, slot, N, P)(obj, i, ref(item))
        if hr & 0xffffffff == 0x887a0002:  # DXGI_ERROR_NOT_FOUND
            break
        check(hr)
        yield item
        i += 1


def open_output(stack, name, floating):
    factory = owned(stack)
    iid = UUID("770aae78-f26f-4dba-a829-253c83d1b387").bytes_le
    check(C.windll.dxgi.CreateDXGIFactory1(iid, ref(factory)))
    for adapter in enumerate_com(stack, factory, 12):
        for output in enumerate_com(stack, adapter, 7):
            desc = C.create_string_buffer(96)
            check(method(output, 7, P)(output, desc))
            if C.wstring_at(desc) != name:
                continue
            device, context, dup = [owned(stack) for _ in range(3)]
            check(C.windll.d3d11.D3D11CreateDevice(adapter, 0, None, 0, None, 0, 7,
                                                  ref(device), None, ref(context)))
            if floating:
                # IDXGIOutput5::DuplicateOutput1. BGRA8 would clip the HDR white patch.
                output5 = query(stack, output, "80a07424-ab52-42eb-833c-0c42fd282d98")
                formats = (N * 2)(10, 87)
                check(method(output5, 26, P, N, N, P, P)(output5, device, 0, 2, formats, ref(dup)))
            else:
                output1 = query(stack, output, "00cddea8-939b-4b83-a340-a685226666cc")
                check(method(output1, 22, P, P)(output1, device, ref(dup)))
            return device, context, dup
    raise OSError("no DXGI output for the selected display")


@contextmanager
def frame(dup):
    info, image = C.create_string_buffer(48), P()
    hr = method(dup, 8, N, P, P)(dup, 50, info, ref(image))
    if hr & 0xffffffff == 0x887a0027:  # DXGI_ERROR_WAIT_TIMEOUT
        yield None, 0, 0
        return
    check(hr)
    try:
        ticks, _, count = struct.unpack_from("<qqI", info)
        yield image, ticks, count
    finally:
        method(image, 2, result=N)(image)
        check(method(dup, 14)(dup))


def count_updates(name, stop, events, ready):
    """No map or readback. Exclude pointer-only events. Keep batches for boundary checks."""
    with ExitStack() as stack:
        _, _, dup = open_output(stack, name, False)
        now, freq = C.c_int64(), C.c_int64()
        C.windll.kernel32.QueryPerformanceFrequency(ref(freq))
        C.windll.kernel32.QueryPerformanceCounter(ref(now))
        epoch = time.time() - now.value / freq.value
        ready.set()
        while not stop.is_set():
            with frame(dup) as (_, ticks, count):
                if ticks and count:
                    events.append((epoch + ticks / freq.value, count))


def hdr_sample(name, x, y):
    """One FP16 scRGB pixel from the white stripe, outside the performance run."""
    with ExitStack() as stack:
        device, context, dup = open_output(stack, name, True)
        for _ in range(40):
            with frame(dup) as (image, ticks, _):
                if not ticks:
                    continue
                tex = query(stack, image, "6f15aaf2-d208-4e89-9ab4-489535d34f9c")
                desc = (N * 11)()
                method(tex, 10, P, result=None)(tex, desc)
                if desc[4] != 10 or not (0 <= x < desc[0] and 0 <= y < desc[1]):
                    raise OSError("expected a landscape FP16 desktop")
                pixel = owned(stack)
                # D3D11_USAGE_STAGING, D3D11_CPU_ACCESS_READ
                desc[:] = [1, 1, 1, 1, 10, 1, 0, 3, 0, 0x20000, 0]
                check(method(device, 5, P, P, P)(device, desc, None, ref(pixel)))
                box = (N * 6)(x, y, 0, x + 1, y + 1, 1)
                copy = method(context, 46, P, N, N, N, N, P, N, P, result=None)
                copy(context, pixel, 0, 0, 0, 0, tex, 0, box)
                mapped = (P * 3)()
                check(method(context, 14, P, N, N, N, P)(context, pixel, 0, 1, 0, mapped))
                try:
                    return struct.unpack("<3e", C.string_at(mapped[0], 6))
                finally:
                    method(context, 15, P, N, result=None)(context, pixel, 0)
    raise OSError("no image while sampling white")
