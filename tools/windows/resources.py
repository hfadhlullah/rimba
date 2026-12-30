"""Gives CEF's bootstrap.exe Rimba's icon and version details (Windows only, called by build.ps1):

    python -I tools/windows/resources.py <exe> <icon.ico> <version, as 1.2.3>

Its own icons and version details (Chromium's) are taken out. CEF's documents name this as the way
to brand the bootstrap; it goes before any signing."""

import ctypes
import struct
import sys
from ctypes import wintypes

ICON, GROUP, VERSION = 3, 14, 16
ENGLISH = 0x409


def version_block(key, value=b"", text=False, children=()):
    """One block of a VERSIONINFO: lengths, name, value and children, each on a 4 byte edge."""
    pad = lambda b: b + b"\0" * (-len(b) % 4)
    body = pad(struct.pack("<HHH", 0, len(value) // (2 if text else 1), int(text)) + key.encode("utf-16-le") + b"\0\0")
    body += value
    for c in children:
        body = pad(body) + c
    return struct.pack("<H", len(body)) + body[2:]


def version_info(version, exe):
    parts = ([int(p) for p in version.split(".")] + [0, 0, 0, 0])[:4]
    high, low = parts[0] << 16 | parts[1], parts[2] << 16 | parts[3]
    fixed = struct.pack("<13I", 0xFEEF04BD, 0x10000, high, low, high, low, 0x3F, 0, 0x40004, 1, 0, 0, 0)
    strings = {
        "CompanyName": "Rimba",
        "FileDescription": "Rimba",
        "FileVersion": version,
        "InternalName": "rimba",
        "OriginalFilename": exe,
        "ProductName": "Rimba",
        "ProductVersion": version,
    }
    table = version_block("040904b0", text=True, children=[
        version_block(k, (v + "\0").encode("utf-16-le"), text=True) for k, v in strings.items()
    ])
    return version_block("VS_VERSION_INFO", fixed, children=[
        version_block("StringFileInfo", text=True, children=[table]),
        version_block("VarFileInfo", text=True, children=[
            version_block("Translation", struct.pack("<HH", ENGLISH, 1200)),
        ]),
    ])


def icon_parts(ico):
    """The pictures of an .ico, and the directory a program holds for them (ids from 1)."""
    count = struct.unpack_from("<HHH", ico)[2]
    pictures, directory = [], struct.pack("<HHH", 0, 1, count)
    for i in range(count):
        head, size, at = struct.unpack_from("<8sII", ico, 6 + 16 * i)
        pictures.append(ico[at:at + size])
        directory += head + struct.pack("<IH", size, i + 1)
    return pictures, directory


def main():
    exe, icon, version = sys.argv[1:]
    k = ctypes.WinDLL("kernel32", use_last_error=True)
    P = ctypes.c_void_p
    each_name = ctypes.WINFUNCTYPE(wintypes.BOOL, P, P, P, P)
    each_language = ctypes.WINFUNCTYPE(wintypes.BOOL, P, P, P, wintypes.WORD, P)
    k.LoadLibraryExW.restype = k.BeginUpdateResourceW.restype = P
    k.LoadLibraryExW.argtypes = [wintypes.LPCWSTR, P, wintypes.DWORD]
    k.FreeLibrary.argtypes = [P]
    k.EnumResourceNamesW.argtypes = [P, P, each_name, P]
    k.EnumResourceLanguagesW.argtypes = [P, P, P, each_language, P]
    k.BeginUpdateResourceW.argtypes = [wintypes.LPCWSTR, wintypes.BOOL]
    k.UpdateResourceW.argtypes = [P, P, P, wintypes.WORD, P, wintypes.DWORD]
    k.EndUpdateResourceW.argtypes = [P, wintypes.BOOL]

    def ok(result):
        if not result:
            raise ctypes.WinError(ctypes.get_last_error())
        return result

    # What is there: a name is a small number or a text (kept in a buffer of its own).
    old, keep = [], []
    module = ok(k.LoadLibraryExW(exe, None, 2))  # as data, nothing of it runs

    def name_seen(_m, kind, name, _p):
        if name and name >> 16:
            keep.append(ctypes.create_unicode_buffer(ctypes.wstring_at(name)))
            name = ctypes.addressof(keep[-1])
        k.EnumResourceLanguagesW(module, kind, name, each_language(lambda _m, t, _n, lang, _p: old.append((t, name, lang)) or True), None)
        return True

    for kind in (ICON, GROUP, VERSION):
        k.EnumResourceNamesW(module, kind, each_name(name_seen), None)
    k.FreeLibrary(module)

    pictures, directory = icon_parts(open(icon, "rb").read())
    update = ok(k.BeginUpdateResourceW(exe, False))
    for kind, name, lang in old:
        ok(k.UpdateResourceW(update, kind, name, lang, None, 0))
    new = [(ICON, i + 1, p) for i, p in enumerate(pictures)]
    new += [(GROUP, 1, directory), (VERSION, 1, version_info(version, exe.replace("\\", "/").split("/")[-1]))]
    for kind, name, data in new:
        ok(k.UpdateResourceW(update, kind, name, ENGLISH, data, len(data)))
    ok(k.EndUpdateResourceW(update, False))
    print(f"{exe}: {len(old)} resources taken out, {len(new)} put in, version {version}")


if __name__ == "__main__":
    main()
