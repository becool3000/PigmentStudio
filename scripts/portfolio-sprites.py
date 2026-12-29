"""Rebuild the two oil loops from the repo root with the Windows release and FFmpeg."""

import json, random, re, subprocess
from tempfile import TemporaryDirectory
from math import *
from pathlib import Path

exe = "target/release/pigment-studio-ink.exe"


def recipe(s):
    p = [0] * 8
    for k, v in re.findall(r"([YBMWUSRK])(\d+)", s):
        p["YBMWUSRK".index(k)] = int(v)
    return [v / sum(p) for v in p]


palette = list(
    map(
        recipe,
        (
            """K10 K18W1U1 K4W1U1 K2U1W2 K1U1W4 U1K1W9 W1
S2K5R1 S6K2R2 S8R2K1 S8R2Y7 S4R1Y10W1 S2Y6R1W3 Y4R1W7 Y2W14
R4S2 R7Y3 R4Y7 R2Y8 R1Y18 Y7W3 Y3W10 Y1W42
B1Y1K5 B1Y2K4W4 B1Y1K3W7 B1Y1W25 S3K1W2 R3Y2K3W2 R1Y2W12"""
        ).split(),
    )
)


def begin(t):
    global events, angle, last, rand, group
    events = []
    rand = random.Random(804).uniform
    angle = 0.31 * sin(t)
    last = {}
    group = "study"


def load(color, brush):
    if last.get(brush) != color:
        events.extend(
            [
                dict(type="set_mix", recipe=palette[color], brush=brush, clean=True),
                dict(type="auto_flow", brush=brush, enabled=True),
            ]
        )
        last[brush] = color


def dry():
    events.append(dict(type="dry_canvas"))
    last.clear()


def place(x, y):
    return (
        round(320 + x * cos(angle) + y * sin(angle), 2),
        round(65 + y * cos(angle) - x * sin(angle), 2),
    )


def stroke(color, d, points, b="round", lay=1, pick=0.32, taper=False):
    load(color, b)
    ss = []
    for j, (x, y) in enumerate(points):
        X, Y = place(x, y)
        assert 0 < X < 640 and 0 < Y < 640, (X, Y)
        pressure = (
            round(0.15 + 0.85 * sin(pi * j / (len(points) - 1)) ** 0.6, 3)
            if taper
            else 1
        )
        ss.append(dict(x=X, y=Y, pressure=pressure, timestamp_ms=j * 11))
    events.append(
        dict(
            type="stroke",
            group=group,
            brush=b,
            surface="canvas",
            diameter=d,
            auto_follow=True,
            samples=ss,
            transfer=dict(pickup=pick, laydown=lay),
        )
    )


def line(color, d, x, y, X, Y, **kw):
    n = max(4, ceil(hypot(X - x, Y - y) / 10))
    stroke(
        color,
        d,
        [(x + (X - x) * i / n, y + (Y - y) * i / n) for i in range(n + 1)],
        **kw,
    )


def fleck(color, d, x, y, dx, dy, lay=1, pick=0.30, b="filbert"):
    stroke(
        color,
        d,
        [
            (
                x + dx * j / 7 + rand(-0.06, 0.06) * d,
                y + dy * j / 7 + rand(-0.06, 0.06) * d,
            )
            for j in range(8)
        ],
        b,
        lay,
        pick,
        True,
    )


def dot(c, d, x, y, **kw):
    line(c, d, x, y, x + 0.65, y + 0.28, **kw)


def write(name):
    path = folder / (name + ".json")
    path.write_text(
        json.dumps(
            dict(
                format="pigment-studio-recording-v3",
                canvas_width=640,
                canvas_height=640,
                lighting=dict(
                    enabled=True,
                    impasto_depth=0.65,
                    canvas_weave=0.22,
                    specular_sheen=0.052,
                    light_angle_deg=325,
                    light_elevation_deg=47,
                    neural_gloss=True,
                ),
                events=events,
            ),
            separators=(",", ":"),
        )
    )
    return path


def arc(c, d, x, y, rx, ry, start=0, end=tau, **kw):
    n = max(7, ceil((end - start) * max(rx, ry) / 6))
    stroke(
        c,
        d,
        [
            (
                x + rx * cos(start + (end - start) * i / n),
                y + ry * sin(start + (end - start) * i / n),
            )
            for i in range(n + 1)
        ],
        **kw,
    )


def bow(x, w=136):
    return 15 * (x / w) ** 2


def band(c, d, y, w=136, l=-1, r=1, **kw):
    stroke(
        c,
        d,
        [(x, y + bow(x, w)) for x in (w * (l + (r - l) * j / 32) for j in range(33))],
        **kw,
    )


def ring():
    global group
    group = "suspension"
    arc(7, 23, 0, 0, 43, 43)
    arc(8, 19, 0, 0, 43, 43)
    arc(10, 13, 0, 0, 45, 45, 1.62, 5.9)
    arc(12, 8, 0, 0, 46, 46, 2.58, 4.9)
    arc(13, 6, 0, 0, 46, 46, 3.31, 4.18)
    arc(14, 4, 0, 0, 47, 47, 3.8, 4.15)
    arc(7, 5, 0, 0, 39, 39, 0.42, 3.59)
    arc(11, 5, 0, 0, 39, 39, -0.7, 1.47)
    arc(13, 3, 0, 0, 37, 37, -0.45, 0.32)
    for i in range(24):
        a = rand(1.7, 6.8)
        fleck(
            [9, 12, 11, 27][i % 4],
            rand(2, 5),
            43 * cos(a),
            43 * sin(a),
            -9 * sin(a),
            9 * cos(a),
        )
    line(0, 29, 0, 40, 0, 66)
    line(9, 25, -2, 39, -2, 66)
    line(11, 11, -6, 34, -6, 61)
    fleck(13, 7, -10, 30, 2, 25)
    fleck(14, 4, -10, 34, 3, 8)
    line(7, 6, 6, 36, 7, 60)


def body():
    global group
    group = "underpainting"
    ring()
    for y, w in [
        (71, 32),
        (88, 42),
        (112, 51),
        (123, 75),
        (136, 99),
        (150, 116),
        (165, 128),
        (183, 132),
        (198, 124),
    ]:
        line(7, 30, -w + 5, y, w - 5, y)
    for x in range(-110, 111, 20):
        line(7, 31, x, 195, x * 0.94, 420)
    for y, w in [
        (417, 113),
        (428, 118),
        (441, 124),
        (456, 129),
        (470, 133),
        (487, 137),
    ]:
        line(7, 30, -w + 3, y, w - 3, y)
    for side in (-1, 1):
        line(7, 17, side * 137, 166, side * 69, 112)
        line(7, 17, side * 85, 121, side * 43, 99)
        line(7, 15, side * 55, 108, side * 34, 65)
        line(7, 15, side * 143, 485, side * 122, 426)
    for x in range(-95, 96, 12):
        line(6, 29, x, 205, x * 0.91, 399)
    for side in (-1, 1):
        line(7, 19, side * 122, 155, side * 58, 115)
        line(8, 14, side * 123, 152, side * 74, 122)
        line(7, 15, side * 138, 483, side * 115, 425)
        line(7, 14, side * 47, 97, side * 31, 64)
    dry()
    for x in range(-92, 93, 10):
        line(6, 27, x, 204, x * 0.92, 399)
    dry()


def glass(t):
    global group
    group = "firelight"
    f = sin(t - 0.55) * 22 + 7 * cos(3 * t)
    for j in range(-10, 11):
        x = j * 10
        c = [21, 21, 21, 20, 19, 19, 18, 17, 16, 15, 9][abs(j)]
        line(c, 32, x, 199, x * 0.88, 397, b="filbert")
    for i in range(72):
        x = rand(-100, 100)
        y = rand(204, 380)
        c = ([18, 19, 20, 21] if abs(x) < 60 else [9, 15, 17, 18])[i % 4]
        fleck(c, rand(9, 28), x, y, rand(-11, 12), rand(16, 50), rand(0.38, 1.1))
    for i in range(13):
        x = -96 + i * 16
        line(9, 24, x, 194, x * 0.98, 213 + rand(0, 19), b="filbert", lay=0.72)
        line(15, 24, x * 0.94, 406, x * 0.92, 383 - rand(0, 20), b="filbert", lay=0.65)
    for j in range(-4, 5):
        line(20, 31, j * 9, 244 + abs(j) * 8, j * 9, 360, lay=1.8)
    dry()
    # Brush each tongue from the wick toward its wavering tip.
    for j, (c, w, h) in enumerate(
        [(19, 98, 165), (20, 84, 154), (21, 73, 132), (22, 52, 106), (6, 34, 80)]
    ):
        tip = h + 6 * sin(t * 3 + j)
        path = []
        for k in range(24):
            u = k / 23
            x = sin(pi * 2 * u - t) * u * 9 + u * u * f + (-3 + j)
            path.append((x, 370 - tip * u))
        stroke(c, w, path, "filbert", 1.22, 0.55, True)
    for i in range(20):
        x = rand(-42, 42)
        y = rand(276, 360)
        fleck(
            [20, 21, 22, 6][i % 4],
            rand(3, 15),
            x,
            y,
            f * 0.46 + rand(-7, 8),
            rand(-66, -24),
        )
    for side in (-1, 1):
        for i in range(13):
            x = side * rand(51, 94)
            y = rand(228, 383)
            fleck(
                [18, 19, 20, 21][i % 4],
                rand(3, 11),
                x,
                y,
                -side * rand(1, 14),
                -rand(9, 68),
                0.88,
            )
    dry()
    for c, w, offset in [(20, 40, 0), (21, 30, -4), (22, 20, -6), (6, 14, -9)]:
        stroke(
            c,
            w,
            [
                (
                    offset + 9 * sin(5 * u + t) + f * u * u,
                    350 - u * (109 + 7 * sin(3 * t)),
                )
                for u in [k / 17 for k in range(18)]
            ],
            "filbert",
            1.86,
            0.34,
            True,
        )
    for k in range(7):
        q = rand(0, tau)
        fleck(
            6,
            rand(4, 10),
            rand(-24, 24),
            rand(315, 347),
            12 * cos(q),
            -rand(27, 67),
            1.9,
        )
    # Pull lighter paint back into the fire, leaving small mixed edges.
    for j in range(34):
        x = rand(-34, 34)
        y = rand(266, 354)
        fleck(
            [19, 20, 21, 21, 22, 6][j % 6],
            rand(3, 10),
            x,
            y,
            f * 0.24 + rand(-8, 7),
            -rand(8, 42),
            0.72,
            0.86,
        )
    for j in range(12):
        x = rand(-12, 12)
        line(
            6,
            rand(4, 12),
            x,
            336,
            x + f * 0.3,
            308 + rand(-28, 3),
            b="filbert",
            taper=True,
            lay=1.4,
        )
    # Dark wick inside a low bronze cup.
    line(8, 13, 1, 352, 2, 381)
    line(15, 8, 1, 352, 2, 362)
    for j in range(4):
        w = 24 + 7 * j
        line([9, 11, 8, 7][j], 16, -w, 371 + j * 9, w, 371 + j * 9)
    line(13, 4, -22, 365, 16, 365)
    dry()


def cap():
    global group
    group = "copper canopy"
    for x in range(-39, 40, 7):
        c = [7, 9, 10, 12, 11, 9, 8, 1, 7, 9, 10, 8][(x + 39) // 7]
        line(c, 14, x * 0.61, 66, x, 110)
    band(0, 13, 99, 57)
    band(10, 8, 96, 53)
    band(13, 5, 95, 53, -0.8, -0.25)
    band(8, 12, 70, 34)
    band(12, 5, 66, 34, -0.98, 0.31)
    fleck(14, 7, -16, 71, 7, 19)
    # Hammered brass panels diverge away from the narrow chimney.
    for j in range(-16, 17):
        x = j * 7.5
        c = [
            7,
            8,
            9,
            8,
            9,
            10,
            9,
            8,
            7,
            9,
            10,
            27,
            11,
            10,
            8,
            9,
            10,
            9,
            7,
            1,
            2,
            23,
            24,
            23,
            2,
            1,
            8,
            9,
            10,
            8,
            7,
            8,
            1,
        ][j + 16]
        line(c, 24, x * 0.38, 113 + bow(x), x, 161 + bow(x), b="filbert")
    for j in range(72):
        x = rand(-112, 112)
        a = rand(0.48, 0.88)
        c = ([8, 27, 10, 11, 12, 9] if x < 10 else [2, 24, 8, 27, 9, 23])[j % 6]
        fleck(
            c,
            rand(4, 15),
            x * a,
            110 + 80 * (a - 0.4) + bow(x),
            x * rand(0.06, 0.24) + rand(-5, 6),
            rand(8, 22),
            rand(0.5, 1.2),
        )
    for x in [-102, -45, 44, 103]:
        line(7, 8, x * 0.41, 111 + bow(x), x, 160 + bow(x))
        line(11, 6, x * 0.41 - 4, 112 + bow(x), x - 5, 159 + bow(x))
        fleck(13, 4, x * 0.45 - 5, 113 + bow(x), x * 0.27, 23)
    fleck(14, 7, -27, 120, -17, 14)
    fleck(12, 11, -25, 128, -16, 19)
    dry()


def rail(x):
    # A bevel catches the flame on its inside and cool sky outside.
    s = copysign(1, x)
    y = bow(x)
    w = 23 if abs(x) < 90 else 25
    for c, d, o in [
        (0, w + 6, 0),
        (7, w, 0),
        (8, 14, -4 * s),
        (1, 8, 6 * s),
        (11, 5, -10 * s),
    ]:
        line(c, d, x + o, 184 + y, x * 0.91 + o, 417 + y)
    for j in range(24):
        q = rand(0, 0.82)
        a = x * (1 - 0.09 * q)
        o = rand(-8, 8) * s
        c = ([8, 10, 11, 12] if o * s < 0 else [2, 23, 24, 9])[j % 4]
        fleck(
            c,
            rand(2, 7),
            a + o,
            204 + y + q * 211,
            -x * 0.011 + rand(-3, 3),
            rand(6, 44),
            0.89,
        )
    fleck(13, 4, x - 11 * s, 236 + y, -x * 0.022, 55)
    fleck(12, 4, x * 0.94 - 10 * s, 337 + y, -x * 0.015, 35)
    for h in [211, 378]:
        X = x * (1 - 0.09 * (h - 184) / 233)
        dot(7, 14, X, h + y)
        dot(10, 10, X - 1, h + y - 1)
        dot(13, 4, X - 3, h + y - 3)


def rim(y, w):
    for c, d, dy in [
        (7, 31, 8),
        (7, 27, 0),
        (9, 21, -3),
        (10, 13, -6),
        (8, 9, 6),
        (1, 7, 13),
    ]:
        band(c, d, y + dy, w)
    for j in range(80):
        x = rand(-w, w - 7)
        Y = y + bow(x, w)
        c = (
            [23, 24, 27, 11, 10, 9]
            if x < -64 or 25 < x < 91
            else [8, 10, 11, 12, 27, 9]
        )[j % 6]
        fleck(
            c,
            rand(3, 10),
            x,
            Y + rand(-11, 5),
            rand(6, 19),
            rand(-6, 5),
            rand(0.5, 1.1),
        )
    band(12, 5, y - 12, w, -0.86, 0.1)
    band(11, 4, y + 5, w, 0.1, 0.91)
    band(14, 3, y - 13, w, -0.48, -0.23)
    band(13, 3, y + 4, w, 0.48, 0.69)
    for x in [-0.85, -0.43, 0.02, 0.5, 0.87]:
        X = w * x
        Y = y + bow(X, w) - 3
        dot(7, 12, X, Y)
        dot(11, 9, X, Y - 1)
        dot(14, 4, X - 2, Y - 3)


def paint(t):
    global group
    begin(t)
    body()
    glass(t)
    cap()
    group = "bevels"
    for x in [-112, -57, 55, 112]:
        rail(x)
    dry()
    group = "cast bronze"
    for j in range(-14, 15):
        x = j * 9
        c = [
            1,
            2,
            24,
            9,
            8,
            10,
            9,
            11,
            10,
            8,
            1,
            7,
            8,
            9,
            10,
            8,
            7,
            1,
            23,
            24,
            2,
            8,
            9,
            10,
            8,
            7,
            2,
            1,
            8,
        ][j + 14]
        line(c, 19, x * 0.89, 420 + bow(x), x, 457 + bow(x), b="filbert")
    for i in range(36):
        x = rand(-118, 118)
        fleck(
            [27, 10, 23, 11, 9, 24][i % 6],
            rand(3, 13),
            x,
            436 + bow(x),
            rand(-7, 7),
            rand(5, 20),
        )
    band(0, 19, 490, 135)
    band(7, 10, 486, 131)
    band(9, 4, 485, 126)
    dry()
    rim(174, 133)
    rim(408, 119)
    rim(460, 136)
    dry()
    polish(t)


def polish(t):
    global group
    group = "brass glints"
    for s in (-1, 1):
        stroke(
            8,
            9,
            [
                (s * x, y)
                for x, y in [
                    (34, 65),
                    (43, 81),
                    (53, 103),
                    (81, 117),
                    (106, 134),
                    (137, 163),
                ]
            ],
        )
        line(9, 9, s * 120, 428, s * 143, 486)
        line(10, 5, s * 124, 432, s * 140, 478)
        line(10, 5, s * 57, 106, s * 105, 135)
    for k in range(21):
        a = rand(1.92, 6.11)
        fleck(
            [10, 11, 12, 27, 9, 24, 8][k % 7],
            rand(3, 6),
            43 * cos(a),
            43 * sin(a),
            -10 * sin(a),
            10 * cos(a),
            1.58,
        )
    for j in range(28):
        x = rand(-113, 113)
        fleck(
            [9, 10, 23, 27, 11][j % 5],
            rand(4, 12),
            x,
            430 + bow(x),
            x * 0.12,
            rand(9, 18),
            1.5,
        )
    band(11, 4, 439, 123, -0.88, -0.44)
    band(12, 3, 440, 123, 0.21, 0.49)
    for j in range(20):
        x = rand(-100, 100)
        fleck(
            [8, 9, 1, 27][j % 4],
            rand(3, 6),
            x,
            484 + bow(x),
            rand(6, 23),
            rand(-4, 4),
            1.35,
        )
    for s in [-1, 1]:
        for j in range(22):
            x = s * rand(70, 93)
            y = rand(242, 386)
            fleck(
                [17, 18, 19, 10, 12, 16][j % 6],
                rand(2, 9),
                x,
                y,
                -s * rand(1, 6),
                -rand(9, 42),
                1,
                0.83,
            )
        for j in range(9):
            x = s * rand(70, 85)
            fleck(
                20, rand(3, 6), x, rand(285, 330), -s * rand(1, 3), -rand(11, 24), 1.14
            )
    dry()
    for side in (-1, 1):
        line(8, 9, side * 128, 162, side * 79, 128)
        fleck(11, 6, side * 117, 152, -side * 33, -20, 1.6)
    for i in range(2):
        for y, w in [(174, 133), (408, 119), (460, 136)]:
            band(13, 3, y - 12, w, -0.67, 0.01, lay=1.9)
            band(11, 4, y + 6, w, -0.91, 0.61, lay=1.64)
            band(12, 3, y - 11, w, 0.48, 0.86, lay=1.8)
            for x in [-0.85, -0.43, 0.02, 0.5, 0.87]:
                X = w * x
                Y = y + bow(X, w) - 3
                dot(7, 13, X, Y)
                dot(11, 10, X, Y - 1, lay=1.62)
                dot(14, 5, X - 2, Y - 3, lay=1.9)
                line(6, 2, X - 3, Y - 5, X - 1, Y - 5, lay=2)
        arc(12, 5, 0, 0, 46, 46, 2.85, 4.87, lay=1.85)
        arc(14, 3, 0, 0, 46, 46, 3.35, 4.09, lay=2)
        arc(12, 3, 0, 0, 39, 39, -0.38, 1.09, lay=1.9)
        line(13, 4, -9, 34, -8, 56, lay=1.7)
        for x in [-112, -57, 55, 112]:
            s = copysign(1, x)
            y = bow(x)
            line(11, 5, x - 9 * s, 206 + y, 0.91 * x - 9 * s, 391 + y, lay=1.68)
            fleck(13, 4, x - 10 * s, 239 + y, -x * 0.037, 79, 1.95, 0.18)
            for h in (212, 378):
                X = x * (1 - 0.09 * (h - 184) / 233)
                dot(11, 9, X, h + y, lay=1.7)
                dot(14, 4, X - 2, h + y - 2, lay=2)
        for x in [-102, -45, 44, 103]:
            line(12, 4, x * 0.43 - 3, 114 + bow(x), x - 5, 158 + bow(x), lay=1.82)
        for y, w in [(68, 34), (99, 54)]:
            band(12, 5, y, w, -0.9, 0.38, lay=1.78)
            band(14, 3, y, w, -0.63, -0.32, lay=1.92)
        dry()
    for y, w in [(174, 133), (408, 119), (460, 136)]:
        for j in range(36):
            x = rand(-w + 3, w - 12)
            Y = y + bow(x, w)
            c = (
                [23, 24, 25, 27, 11, 9]
                if x < -64 or 25 < x < 91
                else [9, 11, 12, 13, 27, 10]
            )[j % 6]
            fleck(c, rand(2, 6), x, Y + rand(-9, 3), rand(5, 17), rand(-4, 4), 1.42)
        glint = -40 + 32 * sin(t)
        line(
            6,
            3,
            glint - 12,
            y - 12 + bow(glint - 12, w),
            glint + 13,
            y - 12 + bow(glint + 13, w),
            lay=2,
        )
    for j in range(14):
        x = rand(-79, 75)
        Y = rand(119, 145) + bow(x)
        fleck(
            [24, 25, 12, 27, 10, 11][j % 6],
            rand(4, 12),
            x,
            Y,
            x * 0.21,
            rand(8, 19),
            1.6,
        )
    fleck(14, 5, -17, 120, -12, 20, 1.9)
    for y in (78, 89):
        fleck(14, 6, -16, y, -9, 12, 1.8)
    for x in (-90, 88):
        fleck(13, 4, x, 243, -x * 0.17, 88, 1.7)

    # Dry catches and dragging worn copper into the cool areas.
    dry()
    arc(8, 6, 0, 0, 37, 37, 0.1, 3.4)
    for j in range(44):
        a = rand(-1.1, 4.9)
        r = rand(37, 49)
        fleck(
            [7, 8, 10, 11, 12, 27, 9][j % 7],
            rand(2, 5),
            r * cos(a),
            r * sin(a),
            -rand(4, 13) * sin(a),
            rand(5, 13) * cos(a),
            1.42,
            0.86,
        )
    arc(14, 3, 0, 0, 47, 47, 3.84 + 0.18 * sin(t), 4.22 + 0.18 * sin(t), lay=2)
    for side in (-1, 1):
        fleck(12, 6, side * 39, 86, side * 9, 14, 1.45)
        for j in range(14):
            x = side * rand(18, 36)
            y = rand(73, 98)
            fleck(
                [27, 10, 11, 8, 23, 9, 12][j % 7],
                rand(3, 6),
                x,
                y,
                side * 3,
                rand(5, 12),
                1.4,
            )
    for x in (-112, -57, 55, 112):
        s = copysign(1, x)
        for j in range(18):
            q = rand(0.04, 0.78)
            a = x * (1 - 0.09 * q)
            o = rand(-7, 7) * s
            c = ([9, 10, 11, 8, 27, 7] if o * s < 0 else [2, 23, 24, 9, 7, 8])[j % 6]
            fleck(
                c,
                rand(2, 6),
                a + o,
                204 + bow(x) + q * 211,
                -x * 0.01 + rand(-2, 2),
                rand(4, 25),
                1.36,
                0.76,
            )
    for y, w in [(174, 133), (408, 119), (460, 136)]:
        for j in range(22):
            x = rand(-w + 10, w - 16)
            Y = y + bow(x, w)
            fleck(
                [8, 9, 12, 10, 27, 24, 11][j % 7],
                rand(2, 6),
                x,
                Y + rand(-10, 4),
                rand(6, 17),
                rand(-3, 4),
                1,
                0.92,
            )
    # Small white-hot core follows the wick. Cooler reflections lag behind it.
    for j in range(11):
        q = rand(0.1, 0.75)
        x = rand(-8, 8)
        fleck(
            [6, 22, 21][j % 3],
            rand(4, 11),
            x,
            342 - q * 48,
            10 * sin(3 * t + q),
            -rand(10, 33),
            1.7,
            0.86,
        )
    for s in (-1, 1):
        fleck(13, 5, s * 80, 266 + 8 * cos(2 * t), -s * 4, -29, 1.2)
        fleck(22, 3, s * 80, 264 + 8 * cos(2 * t), -s * 1, -11, 1.6)
    fleck(14, 4, -16, 122, -14, 20, 1.96)
    fleck(13, 5, -62, 135, -24, 16, 1.85)
    line(14, 3, -19, 364, -6, 364, lay=2)


# Marsh greens and cool reflected light. Indices 30 through 43.
palette.extend(
    map(
        recipe,
        (
            "B3U2K4 B1Y2K2 B1Y4K1 B1Y6 B1Y12 B1Y60W4 "
            "B1Y105W18 B1Y2W4 B2Y1W9 B1U2K3W1 B1U1W12 "
            "B1Y15S2K1 B1Y42S3W1 B1Y120W30"
        ).split(),
    )
)


def wind(t, x):
    phase = t - x * 0.0029
    return sin(phase) + 0.22 * sin(2 * phase - 0.2)


def blade(t, root, dx, h, bend, width, scheme, detail):
    # The anchored base rises first, then bends into a wind-driven arc.
    shadow, mid, lit, edge = scheme

    def curve(c, w, offset, lo, hi, lay, pick):
        path = []
        for k in range(21):
            u = lo + (hi - lo) * k / 20
            swing = wind(t - u * 0.58, root + u * dx) * u**1.7 * h * 0.093
            x = root + dx * u * u + offset * (1 - u**3) + swing
            y = 459 - h * (1.48 * u - 0.48 * u * u) + bend * u**3 + swing * dx * 0.001
            path.append((x, y))
        for start, end, scale in (
            (0, 6, 0.9),
            (6, 9, 0.82),
            (9, 12, 0.72),
            (12, 14, 0.57),
            (14, 16, 0.43),
            (16, 18, 0.29),
            (18, 19, 0.16),
            (19, 20, 0.08),
        ):
            stroke(
                c,
                w * scale,
                path[start : end + 1],
                "round" if end >= 14 else "filbert",
                lay,
                pick,
                False,
            )

    curve(shadow, width, 0, 0, 1, 1.55, 0.38)
    curve(mid, width * 0.68, -width * 0.11, 0.04, 1, 1.55, 0.64)
    if detail:
        curve(lit, width * 0.49, -width * 0.19, 0.11, 0.98, 1.6, 0.61)
        curve(mid, width * 0.32, width * 0.18, 0.16, 0.87, 1.3, 0.45)
        curve(edge, width * 0.15, -width * 0.26, rand(0.19, 0.4), 0.99, 1.86, 0.23)
        curve(lit, width * 0.18, -width * 0.25, 0.04, 0.36, 1.4, 0.71)
        curve(shadow, width * 0.15, width * 0.12, 0.03, 0.44, 0.78, 0.86)
        for i in range(5):
            u = rand(0.19, 0.7)
            curve(
                [edge, lit, mid, shadow, edge][i],
                width * rand(0.055, 0.14),
                rand(-0.31, 0.21) * width,
                u,
                u + rand(0.06, 0.26),
                1.65,
                0.55,
            )


def cattail(t, x, dx, top, length, w):
    center = x + dx + wind(t - 0.5, x) * 24
    slant = dx * 0.29 + wind(t - 0.82, x) * 11

    def stalk(c, width, offset):
        stroke(
            c,
            width,
            [
                (x + (center - x) * u**1.6 + offset, 456 + (top - 456) * u)
                for u in [j / 24 for j in range(25)]
            ],
            lay=1.65,
        )

    stalk(31, 14, 0)
    stalk(33, 9, -2)
    stalk(35, 4, -5)

    def down(u, off=0):
        return (center + slant * u + off, top - u * length)

    line(10, 5, *down(0.84), *down(1.33))
    line(13, 3, *down(1.13, -1), *down(1.3, -1))
    for c, d, offset in [
        (7, 1, 0),
        (9, 0.86, -0.05),
        (15, 0.59, -0.14),
        (10, 0.4, -0.25),
        (11, 0.2, -0.34),
    ]:
        line(c, w * d, *down(0, offset * w), *down(1, offset * w), lay=1.56)
    for i in range(46):
        u = rand(-0.04, 1)
        off = rand(-0.41, 0.4) * w
        color = ([10, 11, 12, 9, 27] if off < 0 else [7, 8, 9, 15, 28])[i % 5]
        fleck(
            color,
            rand(3, 9),
            *down(u, off),
            slant * 0.09 + rand(-3, 3),
            -rand(3, 12),
            1.32,
        )
    dry()
    for j in range(22):
        u = rand(-0.05, 1.02)
        o = rand(-0.38, 0.2) * w
        fleck(
            [10, 11, 9, 12, 15, 8][j % 6],
            rand(3, 7),
            *down(u, o),
            slant * 0.06,
            -rand(4, 12),
            1.66,
        )
    fleck(13, 5, *down(0.52, -0.34 * w), slant * 0.43, -length * 0.43, 1.92)
    dot(14, 4, *down(0.97, -0.27 * w), lay=2)


def dragonfly(t):
    x = 154 + 35 * sin(t - 0.5)
    y = 47 + 19 * sin(2 * t) + 7 * cos(t)
    tilt = 0.46 + 0.22 * cos(t)

    def pt(a, b):
        return x + a * cos(tilt) - b * sin(tilt), y + a * sin(tilt) + b * cos(tilt)

    for side in [-1, 1]:
        for j in [0, 1]:
            wing = sin(4 * t + 0.65 * j)
            a = -34 + 52 * j + side * 19 * wing
            b = side * (37 + 17 * wing)
            for c, w, off in [(39, 21, 0), (40, 17, -1), (5, 11, -3), (14, 5, -6)]:
                stroke(
                    c,
                    w,
                    [
                        pt(1, 0),
                        pt(0.38 * a + off, 0.39 * b),
                        pt(0.76 * a + off, 0.8 * b),
                        pt(a, b),
                    ],
                    "filbert",
                    1.71,
                    0.37,
                    True,
                )
            line(6, 2, *pt(1, 0), *pt(a, b), lay=1.95)
    dry()
    line(0, 7, *pt(0, 0), *pt(66, 6))
    line(37, 4, *pt(0, -1), *pt(65, 4), lay=1.82)
    for k in range(4):
        dot(26, 4, *pt(21 + 11 * k, 1 + 1 * k), lay=1.92)
    line(30, 15, *pt(-16, 0), *pt(10, 0))
    line(38, 8, *pt(-14, -3), *pt(6, -2), lay=1.84)
    dry()
    line(38, 6, *pt(-13, -3), *pt(5, -2), lay=1.92)
    for j in range(6):
        dot(26, 3, *pt(16 + j * 8, j * 0.7), lay=2)
    for side in [-1, 1]:
        dot(23, 10, *pt(-16, 5 * side))
        dot(14, 6, *pt(-17, 4 * side - 2), lay=2)


def reeds(t):
    global angle, group
    begin(t)
    angle = 0
    group = "deep bank"
    cool = (30, 31, 37, 26)
    sun = (31, 33, 35, 43)
    olive = (31, 41, 42, 36)
    blue = (39, 30, 38, 40)
    for j in range(23):
        x = rand(-165, 165)
        dx = rand(-65, 65) + x * 0.24
        blade(
            t,
            x,
            dx,
            rand(120, 273),
            rand(-12, 80),
            rand(17, 44),
            [cool, blue, olive][j % 3],
            False,
        )
    dry()
    group = "seed heads"
    for spec in [
        (-121, -50, 186, 88, 42),
        (10, 8, 102, 111, 49),
        (118, 62, 214, 76, 39),
    ]:
        cattail(t, *spec)
    dry()
    group = "leaf fans"
    for j, spec in enumerate(
        [
            (-170, -93, 211, 44, 43, cool),
            (-128, -90, 289, 40, 39, olive),
            (-100, 26, 337, 13, 51, blue),
            (-54, -81, 255, 15, 50, sun),
            (-40, 127, 328, -20, 52, cool),
            (0, -8, 293, 9, 51, olive),
            (69, 79, 327, 21, 47, blue),
            (90, 149, 235, 77, 69, sun),
            (152, 103, 182, 42, 52, cool),
            (179, 69, 108, 21, 36, olive),
        ]
    ):
        blade(t, *spec, True)
    dry()
    for spec in [
        (-170, -62, 127, 34, 26, sun),
        (-123, -48, 191, -12, 36, blue),
        (-105, 40, 203, -14, 36, cool),
        (-102, 139, 350, 36, 54, sun),
        (-55, -51, 156, 15, 33, olive),
        (-21, 87, 213, 2, 44, cool),
        (24, -85, 246, 3, 48, blue),
        (36, 125, 258, 48, 49, olive),
        (72, -23, 178, 57, 44, sun),
        (112, -12, 214, 1, 41, cool),
        (131, 72, 184, 34, 43, blue),
        (163, 65, 93, 14, 25, sun),
    ]:
        blade(t, *spec, True)
    for j in range(32):
        x = rand(-195, 197)
        h = rand(32, 124)
        fleck(
            [31, 32, 24, 37, 41, 34][j % 6],
            rand(5, 18),
            x,
            459,
            rand(-29, 29) + 9 * wind(t, x),
            -h,
            1.4,
        )
    dry()
    for j in range(19):
        x = rand(-184, 178)
        dx = rand(-49, 49) + x * 0.22
        h = rand(70, 225)
        bend = rand(-12, 32)
        c = [34, 26, 35, 37, 36, 31, 42, 43, 24, 38][j % 10]
        p = [
            (
                x + dx * u * u + wind(t - u * 0.58, x) * u**1.7 * h * 0.093,
                458 - h * u + bend * u**3,
            )
            for u in [k / 16 for k in range(17)]
        ]
        stroke(c, rand(3, 8), p[:10], "filbert", 1.65, 0.6)
        stroke(c, rand(2, 4), p[9:14], "filbert", 1.85, 0.56)
        stroke(c, 1.8, p[13:], "round", 1.85, 0.51)
    dry()
    for root, dx, h, bend, color in [
        (-102, 139, 350, 36, 36),
        (36, 125, 258, 48, 42),
        (-123, -48, 191, -12, 26),
        (112, -12, 214, 1, 26),
        (-21, 87, 213, 2, 36),
        (-170, -62, 127, 34, 36),
    ]:
        for j in range(11):
            u = rand(0.08, 0.76)
            off = rand(-9, 8)
            path = []
            for k in range(8):
                q = u + k * 0.018
                sway = wind(t - q * 0.58, root + q * dx) * q**1.7 * h * 0.093
                path.append(
                    (
                        root + dx * q * q + off * (1 - q) + sway,
                        459
                        - h * (1.48 * q - 0.48 * q * q)
                        + bend * q**3
                        + sway * dx * 0.001,
                    )
                )
            stroke(
                [color, 34, 37, color, 43, 32][j % 6],
                rand(2, 7),
                path,
                "filbert",
                1.54,
                0.76,
                True,
            )
    dry()
    group = "water"
    for j in range(11):
        y = 452 + j * 4
        w = 213 - j * 10
        line([30, 39, 31][j % 3], 13, -w, y, w, y + 1, lay=1.4)
    for j in range(115):
        y = rand(443, 525)
        r = 245 - (y - 443) * 2
        x = rand(-r, r)
        length = rand(9, 70)
        p = t * 2 + x * 0.05 + y * 0.13
        c = (
            [12, 13, 19, 42, 35, 27] if abs(x + 10) < 45 else [30, 37, 38, 24, 25, 39]
        )[j % 6]
        fleck(
            c,
            rand(3, 10),
            x - length * 0.5 + 11 * sin(p),
            y + 2 * cos(p),
            length,
            rand(-2, 2),
            1.47,
            0.57,
        )
    for i in range(12):
        x = rand(-124, 101)
        y = rand(453, 506)
        fleck(
            14 if i % 3 == 0 else 26,
            rand(2, 5),
            x + 11 * sin(2 * t + i),
            y,
            rand(8, 36),
            0,
            1.8,
        )
    dry()
    for j in range(48):
        x = rand(-201, 156)
        p = x * 0.029 + t * 2
        y = rand(450, 510)
        x *= 1 - (y - 450) * 0.008
        c = [26, 37, 40, 24, 38, 13 if abs(x) < 70 else 26][j % 6]
        fleck(
            c,
            rand(2, 6),
            x + 10 * cos(p),
            y + 3 * sin(p),
            rand(12, 49),
            rand(-2, 2),
            1.62,
            0.43,
        )
    for j in range(17):
        x = rand(-70, 33)
        y = rand(452, 513)
        fleck(
            [13, 14, 12, 19][j % 4],
            rand(2, 6),
            x + 6 * cos(t * 2 + x),
            y,
            rand(7, 35),
            rand(-1, 2),
            1.81,
        )
    group = "hover"
    dragonfly(t)


if __name__ == "__main__":
    out = Path("crates/pigment-web/www/portfolio")
    for name, draw in [("lantern", paint), ("reeds", reeds)]:
        # Never reuse a queue from an earlier version of a stroke recipe.
        with TemporaryDirectory(dir="target") as scratch:
            folder = Path(scratch)
            jobs = []
            for i in range(32):
                draw(tau * i / 32)
                stem = f"frame-{i:02}"
                path = write(stem)
                jobs.append(
                    dict(recording=path.name, out=stem + ".png", mode="transparent")
                )
            queue = folder / "queue.json"
            queue.write_text(json.dumps(dict(workers=2, jobs=jobs)))
            subprocess.run([exe, "--production", queue], check=True)
            if not all((folder / job["out"]).is_file() for job in jobs):
                raise RuntimeError("Incomplete frame set for " + name)
            subprocess.run(
                [
                    "ffmpeg",
                    "-loglevel",
                    "error",
                    "-y",
                    "-framerate",
                    "20",
                    "-i",
                    folder / "frame-%02d.png",
                    "-vf",
                    "format=rgba,scale=256:256:flags=lanczos,tile=8x4",
                    "-frames:v",
                    "1",
                    out / (name + ".png"),
                ],
                check=True,
            )
