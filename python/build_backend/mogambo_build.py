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
import re
import subprocess
import sys
import sysconfig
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


def platform_tag():
    """The wheel tag for this machine."""
    plat = sysconfig.get_platform().replace("-", "_").replace(".", "_")
    if plat.startswith("linux"):
        # The executable is built for the oldest glibc the release builds
        # target; see the publish workflow.
        return "manylinux_2_17_" + plat.split("_", 1)[1]
    return plat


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
    subprocess.run(
        ["cargo", "build", "--release", "--locked", "--bin", "mogambo"],
        cwd=REPO,
        check=True,
    )
    exe = "mogambo.exe" if sys.platform == "win32" else "mogambo"
    return os.path.join(REPO, "target", "release", exe)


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
    return write_wheel(build_binary(), platform_tag(), wheel_directory)


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--binary", help="the mogambo executable; built with Cargo if omitted")
    parser.add_argument("--platform", help="the wheel's platform tag; this machine's if omitted")
    parser.add_argument("--out", default="dist", help="where to write the wheel")
    args = parser.parse_args()
    binary = args.binary or build_binary()
    print(write_wheel(binary, args.platform or platform_tag(), args.out))


if __name__ == "__main__":
    main()
