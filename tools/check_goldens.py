#!/usr/bin/env python3
"""Checks the golden reports' volumes and areas against sums done by hand.

A golden report records what Mogambo measured, so it cannot say whether the
part is the part that was meant: holes that missed their body would be
recorded as faithfully as holes that went through. Each figure here is
worked out from the script's dimensions alone, as a closed form or, for
the crossing cylinders of the tee, an integral done numerically.

    python3 tools/check_goldens.py
"""

import json
import sys
from math import pi, sqrt
from pathlib import Path

GOLDEN = Path(__file__).resolve().parent.parent / "crates/mogambo-cli/tests/golden"


def integral(f, a, b, n=20000):
    """Simpson's rule."""
    h = (b - a) / n
    total = f(a) + f(b)
    for i in range(1, n):
        total += f(a + i * h) * (4 if i % 2 else 2)
    return total * h / 3


def crossing(a, big):
    """The part of a cylinder of radius `a`, running outward from the axis
    of one of radius `big` that it meets squarely, that lies inside it."""
    return integral(lambda y: 2 * sqrt(max(a * a - y * y, 0.0)) * sqrt(big * big - y * y), -a, a)


def round_ellipse(a, b):
    """The length round an ellipse, by the Gauss-Kummer series."""
    h = ((a - b) / (a + b)) ** 2
    total = term = 1.0
    for n in range(1, 80):
        term *= ((2 * n - 3) / (2 * n)) ** 2 * h
        total += term
    return pi * (a + b) * total


def frustum(r1, r2, h):
    return pi * h / 3 * (r1 * r1 + r1 * r2 + r2 * r2)


def hole(r, depth):
    """What a hole through a wall does to its area: two openings less, and
    its own wall more."""
    return 2 * pi * r * depth - 2 * pi * r * r


# The bracket's L, 60 long, before its holes.
L_VOLUME = (40 * 6 + 44 * 6) * 60
L_AREA = 2 * (40 * 6 + 44 * 6) + 2 * (40 + 50) * 60

# The shaft: a base of radius 6 and length 30, a neck of radius 4 and
# length 10, and a dome of radius 4.
SHAFT = pi * 36 * 30 + pi * 16 * 10 + 2 / 3 * pi * 64
# The tee before its bores: a run of radius 12 and a branch of radius 8.
TEE = pi * 144 * 80 + pi * 64 * 30 - crossing(8, 12)
# A cone from radius 20 to 10 over 30; five up, its radius is this.
AT_FIVE = 20 - 5 / 3
# The rounded box: a core, grown by the radius.
A, B, C, R = 36, 16, 6, 2

# For each report, its measurements in order: (volume, area or None), and
# how closely Mogambo must agree.
HAND = {
    "plate": (
        [
            # 60 by 30 by 8 with two holes of 6.5, then 90 wide with holes of 8.5.
            (60 * 30 * 8 - 2 * pi * 3.25**2 * 8, 2 * (60 * 30 - 2 * pi * 3.25**2) + 2 * 90 * 8 + 4 * pi * 3.25 * 8),
            (90 * 30 * 8 - 2 * pi * 4.25**2 * 8, 2 * (90 * 30 - 2 * pi * 4.25**2) + 2 * 120 * 8 + 4 * pi * 4.25 * 8),
        ],
        1e-12,
    ),
    "bracket": (
        # An L 60 long: a base 40 by 6 and an upright 50 by 6, with two holes
        # through each; the base's go from 6.5 to 8.5 across.
        [
            (L_VOLUME - 4 * pi * 3.25**2 * 6, L_AREA + 4 * hole(3.25, 6)),
            (L_VOLUME - 2 * pi * 4.25**2 * 6 - 2 * pi * 3.25**2 * 6, L_AREA + 2 * hole(4.25, 6) + 2 * hole(3.25, 6)),
        ],
        1e-12,
    ),
    "bushing": (
        # A flange ring and a body ring, turned; four bolt holes through the
        # flange; then the body 15 longer.
        [
            (pi * 6480, pi * 2808),
            (pi * 6480 - 4 * pi * 2.75**2 * 5, pi * 2808 + 4 * hole(2.75, 5)),
            (pi * (6480 + 108 * 15) - 4 * pi * 2.75**2 * 5, pi * (2808 + 360 + 180) + 4 * hole(2.75, 5)),
        ],
        1e-12,
    ),
    "pin": (
        # A half ball of radius 4, a shank 20 long, a taper to radius 2 and a point.
        [(2 / 3 * pi * 64 + pi * 16 * 20 + frustum(4, 2, 4) + pi * 4 * 4 / 3, 2 * pi * 16 + 2 * pi * 4 * 20 + pi * 6 * sqrt(20) + pi * 2 * sqrt(20))],
        1e-12,
    ),
    "shaft": (
        [
            (SHAFT, pi * 36 + 2 * pi * 6 * 30 + pi * 20 + 2 * pi * 4 * 10 + 2 * pi * 16),
            # Less what lies under a slanted plane that crosses the axis 4 up,
            (SHAFT - pi * 36 * 4, None),
            # and the dome's cap above half its height.
            (SHAFT - pi * 36 * 4 - pi * 4 * (12 - 2) / 3, None),
        ],
        1e-12,
    ),
    "tee": (
        [(TEE, None), (TEE - (pi * 81 * 80 + pi * 36 * 30 - crossing(6, 9)), None)],
        1e-8,
    ),
    "nozzle": (
        [
            (frustum(20, 10, 30), pi * 30 * sqrt(1000) + pi * 500),
            # On a plate 60 square and 5 thick, bored 12 through.
            (60 * 60 * 5 + frustum(AT_FIVE, 10, 25) - pi * 36 * 30, None),
        ],
        1e-12,
    ),
    "offset": (
        # A cone leaning over has the volume of one standing: its sections
        # are the same circles. Alone it agrees to the last digit. With
        # the plate joined on, the plate's top cuts the cone's freeform
        # side in a curve that is traced, to within a fraction of the
        # resolution, and not a circle known exactly: the second volume is
        # out by about a part in a thousand million for that, which was
        # found by joining the plate below the cone instead, where the
        # edges are the cone's own circle and the volume agrees to the
        # last digit again.
        [(frustum(20, 10, 30), None), (60 * 60 * 5 + frustum(AT_FIVE, 10, 25) - pi * 16 * 30, None)],
        1e-8,
    ),
    "hollow": (
        [(30 * 20 * 10 - 26 * 16 * 6, 2 * (600 + 300 + 200) + 2 * (26 * 16 + 26 * 6 + 16 * 6))],
        1e-12,
    ),
    "shelled": (
        # A 40 by 30 by 20 box with a 10 square boss 5 high and a hole of
        # radius 3 through it, then hollowed to walls of 2 and opened below:
        # the hollow is 36 by 26 by 18 with a 6 square core 5 high in the
        # boss, less a tube of radius 5 left standing round the hole. Its
        # area, face by face: outside, top, boss, rim below, hole, inside
        # walls, ceiling, core and the tube.
        [
            (
                24000 + 500 - pi * 9 * 20,
                2 * (1200 - pi * 9) + 2 * 70 * 20 + 4 * 10 * 5 + 2 * pi * 3 * 20,
            ),
            (
                24000 + 500 - pi * 9 * 20 - (36 * 26 * 18 + 36 * 5 - pi * 25 * 18),
                2800 + (1100 - pi * 9) + 200 + 100 + (264 + pi * 16) + pi * 120
                + 2232 + (900 - pi * 25) + 120 + 36 + pi * 180,
            ),
        ],
        1e-12,
    ),
    "deleted": (
        # A 40 by 30 by 10 plate with a hole of radius 3 through it, a boss
        # of radius 4 standing 5 high, and a blind hole of radius 2, 4
        # deep; then the through hole and the boss are deleted, and the
        # plate has only the blind hole. A hole through takes its two
        # openings from the area and adds its wall; a boss or a blind hole
        # adds its wall alone, its end standing in for what it covers.
        [
            (
                12000 - pi * 9 * 10 + pi * 16 * 5 - pi * 4 * 4,
                3800 + hole(3, 10) + 2 * pi * 4 * 5 + 2 * pi * 2 * 4,
            ),
            (12000 - pi * 4 * 4, 3800 + 2 * pi * 2 * 4),
        ],
        1e-12,
    ),
    "reseamed": (
        # A rod of radius 10 in three pieces, 12, 4 and 6 long, each drawn
        # on axes turned differently about the rod's axis: a rod 22 long.
        [(pi * 100 * 22, 2 * pi * 100 + 2 * pi * 10 * 22)],
        1e-12,
    ),
    "pushed": (
        # A 40 by 30 by 10 plate with a hole of radius 3 through it and a
        # boss of radius 4 standing 5 high; then the hole's wall is pushed
        # in to the body by 1, which widens it to 4, and the boss's wall
        # out by 1, to 5.
        [
            (
                12000 - pi * 9 * 10 + pi * 16 * 5,
                3800 + hole(3, 10) + 2 * pi * 4 * 5,
            ),
            (
                12000 - pi * 16 * 10 + pi * 25 * 5,
                3800 + hole(4, 10) + 2 * pi * 5 * 5,
            ),
        ],
        1e-12,
    ),
    "ridge": (
        # A bar 10 long whose section is a trapezium, 40 at the foot and
        # 20 wide 20 up, its sides each sqrt(10^2 + 20^2) long; then its
        # top pushed out by 20, to where the sides meet: a triangle 40
        # wide and 40 high, its sides sqrt(20^2 + 40^2).
        [
            (600 * 10, 2 * 600 + 40 * 10 + 20 * 10 + 2 * 10 * sqrt(500)),
            (800 * 10, 2 * 800 + 40 * 10 + 2 * 10 * sqrt(2000)),
        ],
        1e-12,
    ),
    "elliptical": (
        # An ellipse of radii 20 and 10, turned 30 degrees, extruded by 5:
        # pi a b h, and its two ends with the length round it times 5.
        # Then a slot through it that is an ellipse of radii 12 and 3 about
        # the same centre and turned the same, so wholly inside it: less
        # the slot, and with the slot's wall for its two ends.
        [
            (pi * 200 * 5, 2 * pi * 200 + 5 * round_ellipse(20, 10)),
            (
                pi * (200 - 36) * 5,
                2 * pi * (200 - 36) + 5 * (round_ellipse(20, 10) + round_ellipse(12, 3)),
            ),
        ],
        1e-12,
    ),
    "rounded": (
        [(A * B * C + 2 * R * (A * B + B * C + C * A) + pi * R * R * (A + B + C) + 4 / 3 * pi * R**3, 2 * (A * B + B * C + C * A) + 2 * pi * R * (A + B + C) + 4 * pi * R * R)],
        1e-12,
    ),
}


def main():
    failed = False
    for name, (hand, within) in HAND.items():
        report = json.loads((GOLDEN / f"{name}.expected.json").read_text())
        measured = [r for r in report["results"] if "volume" in r]
        if len(measured) != len(hand):
            print(f"{name}: {len(measured)} measurements, {len(hand)} worked out by hand")
            failed = True
            continue
        for k, ((volume, area), got) in enumerate(zip(hand, measured)):
            for what, want in (("volume", volume), ("area", area)):
                if want is None:
                    continue
                off = abs(got[what] - want) / abs(want)
                ok = off <= within
                failed |= not ok
                print(f"{'ok  ' if ok else 'FAIL'} {name} {k + 1} {what}: by hand {want!r}, measured {got[what]!r}")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
