"""Builds the mogambo wheel, using only the Python standard library.

A wheel is a ZIP archive with a fixed layout (PEP 427): the package, the
`mogambo` executable it drives, and metadata. This module is both the
package's PEP 517 build backend, so that `pip install ./python` works where
Rust is installed, and a command for release builds:

    python python/build_backend/mogambo_build.py --binary PATH --platform TAG --out DIR
"""

import argparse
import base64
import hashlib
import os
import platform
import re
import subprocess
import sys
import zipfile

HERE = os.path.dirname(os.path.abspath(__file__))
PYTHON_DIR = os.path.dirname(HERE)
REPO = os.path.dirname(PYTHON_DIR)
PACKAGE = os.path.join(PYTHON_DIR, "src", "mogambo")
# A fixed date for every entry, so the same inputs give the same wheel.
EPOCH = (1980, 1, 1, 0, 0, 0)


def version():
    with open(os.path.join(PACKAGE, "__init__.py"), encoding="utf-8") as f:
        return re.search(r'^__version__ = "([^"]+)"', f.read(), re.M).group(1)


def metadata(v):
    with open(os.path.join(PYTHON_DIR, "README.md"), encoding="utf-8") as f:
        readme = f.read()
    return (
        "Metadata-Version: 2.4\n"
        "Name: mogambo\n"
        f"Version: {v}\n"
        "Summary: Python interface to Mogambo, an open-source 3D CAD system written in Rust.\n"
        "Home-page: https://github.com/mogambo-studio/mogambo\n"
        "License-Expression: Apache-2.0\n"
        "License-File: LICENSE\n"
        "Requires-Python: >=3.9\n"
        "Classifier: Development Status :: 2 - Pre-Alpha\n"
        "Classifier: Programming Language :: Python :: 3\n"
        "Classifier: Topic :: Scientific/Engineering\n"
        "Description-Content-Type: text/markdown\n"
        "\n" + readme
    )


def architectures(binary):
    """The system and processors an executable is built for, read from its
    own header: ("macos", {"arm64", "x86_64"}) for a universal one."""
    with open(binary, "rb") as f:
        head = f.read(4096)
    macho = {0x0100000C: "arm64", 0x01000007: "x86_64"}
    if head[:4] == b"\xcf\xfa\xed\xfe":
        return "macos", {macho.get(int.from_bytes(head[4:8], "little"), "unknown")}
    if head[:4] == b"\xca\xfe\xba\xbe":
        # A universal file: a count, then one 20-byte entry for each.
        count = int.from_bytes(head[4:8], "big")
        return "macos", {
            macho.get(int.from_bytes(head[8 + 20 * k : 12 + 20 * k], "big"), "unknown")
            for k in range(count)
        }
    if head[:4] == b"\x7fELF":
        machine = int.from_bytes(head[18:20], "little")
        return "linux", {{62: "x86_64", 183: "aarch64"}.get(machine, "unknown")}
    if head[:2] == b"MZ":
        at = int.from_bytes(head[0x3C:0x40], "little")
        machine = int.from_bytes(head[at + 4 : at + 6], "little")
        return "windows", {{0x8664: "amd64", 0xAA64: "arm64"}.get(machine, "unknown")}
    raise RuntimeError(f"{binary} is not an executable of a kind known here")


def platform_tag(binary):
    """The wheel tag for an executable built on this machine: what the
    executable itself is, not what the Python running this happens to be.
    The two differ where an Intel Python runs on Apple silicon."""
    system, archs = architectures(binary)
    if "unknown" in archs:
        raise RuntimeError(f"{binary} is built for a processor not known here")
    if system == "macos":
        if archs == {"arm64", "x86_64"}:
            return "macosx_11_0_universal2"
        # The oldest macOS each of Rust's Apple targets runs on.
        return "macosx_11_0_arm64" if archs == {"arm64"} else "macosx_10_12_x86_64"
    (arch,) = archs
    if system == "windows":
        return "win_" + arch
    # Linked against this machine's C library, so for machines like it:
    # release builds are static and say so with --platform.
    return "linux_" + arch


def check_tag(binary, tag):
    """Refuses a tag that names a processor the executable is not for."""
    _, archs = architectures(binary)
    named = {
        a
        for a, words in {
            "arm64": ("arm64", "aarch64", "universal2"),
            "x86_64": ("x86_64", "amd64", "universal2"),
            "aarch64": ("aarch64",),
            "amd64": ("amd64",),
        }.items()
        if any(w in tag for w in words)
    }
    if not archs <= named:
        raise RuntimeError(
            f"the tag {tag} does not cover what {binary} is built for: {', '.join(sorted(archs))}"
        )
    if "universal2" in tag and archs != {"arm64", "x86_64"}:
        raise RuntimeError(f"the tag {tag} promises both Apple processors; {binary} has one")


def write_wheel(binary, tag, out_dir):
    """Writes the wheel and returns its file name."""
    v = version()
    dist = f"mogambo-{v}.dist-info"
    exe = "mogambo.exe" if binary.endswith(".exe") else "mogambo"
    entries = []
    for name in sorted(os.listdir(PACKAGE)):
        if name.endswith(".py"):
            with open(os.path.join(PACKAGE, name), "rb") as f:
                entries.append((f"mogambo/{name}", f.read(), 0o644))
    with open(binary, "rb") as f:
        entries.append((f"mogambo/bin/{exe}", f.read(), 0o755))
    with open(os.path.join(PYTHON_DIR, "LICENSE"), "rb") as f:
        entries.append((f"{dist}/licenses/LICENSE", f.read(), 0o644))
    entries.append((f"{dist}/METADATA", metadata(v).encode(), 0o644))
    wheel = (
        "Wheel-Version: 1.0\n"
        "Generator: mogambo_build\n"
        "Root-Is-Purelib: false\n"
        f"Tag: py3-none-{tag}\n"
    )
    entries.append((f"{dist}/WHEEL", wheel.encode(), 0o644))
    record = []
    for name, data, _ in entries:
        digest = base64.urlsafe_b64encode(hashlib.sha256(data).digest()).rstrip(b"=").decode()
        record.append(f"{name},sha256={digest},{len(data)}")
    record.append(f"{dist}/RECORD,,")
    entries.append((f"{dist}/RECORD", ("\n".join(record) + "\n").encode(), 0o644))

    filename = f"mogambo-{v}-py3-none-{tag}.whl"
    os.makedirs(out_dir, exist_ok=True)
    with zipfile.ZipFile(os.path.join(out_dir, filename), "w", zipfile.ZIP_DEFLATED) as z:
        for name, data, mode in entries:
            info = zipfile.ZipInfo(name, EPOCH)
            info.external_attr = (0o100000 | mode) << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            z.writestr(info, data)
    return filename


def build_binary():
    """Builds the executable with Cargo and returns its path."""
    if not os.path.exists(os.path.join(REPO, "Cargo.toml")):
        raise RuntimeError(
            "building mogambo from source needs the whole repository beside the "
            "python directory, and pip 21.3 or later, which builds in place"
        )
    command = ["cargo", "build", "--release", "--locked", "--bin", "mogambo"]
    directory = os.path.join(REPO, "target")
    if sys.platform == "darwin":
        # For the processor this Python is built for, which pip will ask the
        # wheel to match: an Intel Python on Apple silicon gets an Intel
        # executable. Cargo says how to add the target if it is missing.
        target = {"arm64": "aarch64-apple-darwin", "x86_64": "x86_64-apple-darwin"}.get(
            platform.machine()
        )
        if target:
            command += ["--target", target]
            directory = os.path.join(directory, target)
    subprocess.run(command, cwd=REPO, check=True)
    exe = "mogambo.exe" if sys.platform == "win32" else "mogambo"
    return os.path.join(directory, "release", exe)


# PEP 517 hooks.


def get_requires_for_build_wheel(config_settings=None):
    return []


def prepare_metadata_for_build_wheel(metadata_directory, config_settings=None):
    dist = f"mogambo-{version()}.dist-info"
    os.makedirs(os.path.join(metadata_directory, dist), exist_ok=True)
    with open(os.path.join(metadata_directory, dist, "METADATA"), "w", encoding="utf-8") as f:
        f.write(metadata(version()))
    return dist


def build_wheel(wheel_directory, config_settings=None, metadata_directory=None):
    binary = build_binary()
    return write_wheel(binary, platform_tag(binary), wheel_directory)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--binary", help="the mogambo executable; built with Cargo if omitted")
    parser.add_argument("--platform", help="the wheel's platform tag; read from the executable if omitted")
    parser.add_argument("--out", default="dist", help="where to write the wheel")
    args = parser.parse_args()
    binary = args.binary or build_binary()
    if args.platform:
        check_tag(binary, args.platform)
    print(write_wheel(binary, args.platform or platform_tag(binary), args.out))


if __name__ == "__main__":
    main()
