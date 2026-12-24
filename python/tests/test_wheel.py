"""The wheel builder names a wheel for what its executable is built for."""

import os
import sys
import tempfile
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "build_backend"))
import mogambo_build  # noqa: E402


def header(start, fields=()):
    """A file that begins with `start`, with values written at offsets."""
    data = bytearray(start.ljust(512, b"\0"))
    for at, value, size, order in fields:
        data[at : at + size] = value.to_bytes(size, order)
    f = tempfile.NamedTemporaryFile(delete=False)
    f.write(bytes(data))
    f.close()
    return f.name


class Tags(unittest.TestCase):
    def setUp(self):
        self.files = {
            "mac-arm": header(b"\xcf\xfa\xed\xfe", [(4, 0x0100000C, 4, "little")]),
            "mac-intel": header(b"\xcf\xfa\xed\xfe", [(4, 0x01000007, 4, "little")]),
            "mac-both": header(
                b"\xca\xfe\xba\xbe",
                [(4, 2, 4, "big"), (8, 0x01000007, 4, "big"), (28, 0x0100000C, 4, "big")],
            ),
            "linux-intel": header(b"\x7fELF", [(18, 62, 2, "little")]),
            "linux-arm": header(b"\x7fELF", [(18, 183, 2, "little")]),
            "windows": header(b"MZ", [(0x3C, 0x80, 4, "little"), (0x84, 0x8664, 2, "little")]),
        }

    def tearDown(self):
        for path in self.files.values():
            os.unlink(path)

    def test_a_tag_is_read_from_the_executable(self):
        for name, tag in {
            "mac-arm": "macosx_11_0_arm64",
            "mac-intel": "macosx_10_12_x86_64",
            "mac-both": "macosx_11_0_universal2",
            "linux-intel": "linux_x86_64",
            "linux-arm": "linux_aarch64",
            "windows": "win_amd64",
        }.items():
            self.assertEqual(mogambo_build.platform_tag(self.files[name]), tag, name)

    def test_a_tag_given_must_cover_the_executable(self):
        check = mogambo_build.check_tag
        check(self.files["mac-both"], "macosx_11_0_universal2")
        check(self.files["mac-arm"], "macosx_11_0_arm64")
        check(self.files["linux-arm"], "manylinux_2_17_aarch64.musllinux_1_2_aarch64")
        check(self.files["linux-intel"], "manylinux_2_17_x86_64.musllinux_1_2_x86_64")
        check(self.files["windows"], "win_amd64")
        for name, tag in [
            ("mac-arm", "macosx_10_12_x86_64"),
            ("mac-arm", "macosx_11_0_universal2"),
            ("linux-arm", "manylinux_2_17_x86_64"),
            ("windows", "win_arm64"),
        ]:
            with self.assertRaises(RuntimeError, msg=f"{name} as {tag}"):
                check(self.files[name], tag)

    def test_what_is_not_an_executable_is_refused(self):
        script = header(b"#!/bin/sh")
        self.addCleanup(os.unlink, script)
        with self.assertRaises(RuntimeError):
            mogambo_build.platform_tag(script)

    def test_the_running_python_is_recognised(self):
        # A real executable of this system, whatever it is.
        system, archs = mogambo_build.architectures(os.path.realpath(sys.executable))
        self.assertIn(system, {"macos", "linux", "windows"})
        self.assertNotIn("unknown", archs)


if __name__ == "__main__":
    unittest.main()
