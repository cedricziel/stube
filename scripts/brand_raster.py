"""A small, dependency-free vector rasterizer for the brand marks.

It reads the restricted SVG the marks are drawn in (rect with optional rx, circle, and path with
M L H V A Z in absolute or relative form, circular arcs only, nonzero or even-odd fill) and paints
it with exact horizontal and 8-sample vertical coverage. Standard library only, so the same bytes come out
of every machine and the exporter needs no installed tool.
"""

from __future__ import annotations

import math
import re
import struct
import xml.etree.ElementTree as ET
import zlib
from dataclasses import dataclass
from pathlib import Path

SVG_NS = "{http://www.w3.org/2000/svg}"
SUBROWS = 8
CIRCLE_SEGMENTS = 192
_NUMBER = re.compile(r"[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?")
_COMMANDS = "MmLlHhVvAaZz"
_TOKEN = re.compile(r"[A-Za-z]|[-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?")

Color = tuple[int, int, int]
Polygon = list[tuple[float, float]]


class SvgError(ValueError):
    """The SVG uses something outside the supported subset."""


@dataclass(frozen=True)
class Layer:
    """One painted element: its id, its fill and its outline as polygons (user units).

    Fills follow the element's `fill-rule`: nonzero (the SVG default) or even-odd.
    """

    ident: str
    fill: Color
    polygons: tuple[Polygon, ...]
    full_tile: bool = False
    evenodd: bool = False

    @property
    def is_cut(self) -> bool:
        """A punch-out: erased from one-colour and transparent renditions, tile-coloured elsewhere."""
        return self.ident.startswith("cut")


@dataclass(frozen=True)
class Mark:
    """A parsed mark: the viewBox edge and its layers in paint order."""

    size: float
    layers: tuple[Layer, ...]

    def _points(self) -> list[tuple[float, float]]:
        return [
            point
            for layer in self.layers
            if not layer.full_tile and not layer.is_cut
            for polygon in layer.polygons
            for point in polygon
        ]

    @property
    def bounds(self) -> tuple[float, float, float, float]:
        """Left, top, right, bottom of the mark without its tile and its punch-outs."""
        points = self._points()
        xs, ys = [p[0] for p in points], [p[1] for p in points]
        return min(xs), min(ys), max(xs), max(ys)

    @property
    def center(self) -> tuple[float, float]:
        left, top, right, bottom = self.bounds
        return (left + right) / 2, (top + bottom) / 2

    @property
    def extent(self) -> float:
        """The longer side of the mark's bounds."""
        left, top, right, bottom = self.bounds
        return max(right - left, bottom - top)

    @property
    def radius(self) -> float:
        """The farthest the mark reaches from its centre."""
        cx, cy = self.center
        return max(math.hypot(x - cx, y - cy) for x, y in self._points())


def parse_color(value: str) -> Color:
    text = value.strip().lower()
    if not re.fullmatch(r"#[0-9a-f]{6}", text):
        raise SvgError(f"only #rrggbb fills are supported: {value!r}")
    return int(text[1:3], 16), int(text[3:5], 16), int(text[5:7], 16)


def _arc(
    polygon: Polygon,
    start: tuple[float, float],
    rx: float,
    ry: float,
    large: bool,
    sweep: bool,
    end: tuple[float, float],
) -> None:
    (x1, y1), (x2, y2) = start, end
    if (x1, y1) == (x2, y2):
        return
    rx, ry = abs(rx), abs(ry)
    if rx == 0 or ry == 0:
        polygon.append((x2, y2))
        return
    if rx != ry:
        raise SvgError("only circular arcs are supported")
    radius = rx
    dx, dy = (x1 - x2) / 2, (y1 - y2) / 2
    r = max(radius, math.hypot(dx, dy))
    factor = math.sqrt(max(0.0, (r * r - dx * dx - dy * dy) / (dx * dx + dy * dy)))
    if large == sweep:
        factor = -factor
    cx = factor * dy + (x1 + x2) / 2
    cy = -factor * dx + (y1 + y2) / 2
    a1 = math.atan2(y1 - cy, x1 - cx)
    a2 = math.atan2(y2 - cy, x2 - cx)
    delta = a2 - a1
    if sweep and delta < 0:
        delta += 2 * math.pi
    if not sweep and delta > 0:
        delta -= 2 * math.pi
    steps = max(2, math.ceil(abs(delta) / (2 * math.pi) * CIRCLE_SEGMENTS))
    for i in range(1, steps + 1):
        angle = a1 + delta * i / steps
        polygon.append((cx + r * math.cos(angle), cy + r * math.sin(angle)))


def _tokenize(data: str) -> list[str]:
    """Every command letter and number in [data]; anything else is rejected, not skipped."""
    tokens: list[str] = []
    position = 0
    for match in _TOKEN.finditer(data):
        gap = data[position : match.start()]
        if gap.strip(" \t\r\n,"):
            raise SvgError(f"unsupported path data {gap.strip()!r}")
        tokens.append(match.group())
        position = match.end()
    tail = data[position:]
    if tail.strip(" \t\r\n,"):
        raise SvgError(f"unsupported path data {tail.strip()!r}")
    return tokens


def parse_path(data: str) -> tuple[Polygon, ...]:
    tokens = _tokenize(data)
    polygons: list[Polygon] = []
    polygon: Polygon = []
    x = y = 0.0
    start = (0.0, 0.0)
    command = ""
    i = 0

    def number() -> float:
        nonlocal i
        if i >= len(tokens) or tokens[i] in _COMMANDS:
            raise SvgError("a path command is missing its numbers")
        value = float(tokens[i])
        i += 1
        return value

    while i < len(tokens):
        if re.fullmatch(r"[A-Za-z]", tokens[i]):
            command = tokens[i]
            i += 1
            if command in "Zz":
                if polygon:
                    polygons.append(polygon)
                polygon = []
                x, y = start
                continue
        relative = command.islower()
        kind = command.upper()
        if not polygon and kind != "M":
            # After a close, a drawing command begins a new subpath at the restored current point.
            polygon = [(x, y)]
        if kind == "M":
            nx, ny = number(), number()
            if relative:
                nx, ny = x + nx, y + ny
            if polygon:
                polygons.append(polygon)
            x, y = nx, ny
            start = (x, y)
            polygon = [(x, y)]
            command = "l" if relative else "L"
        elif kind == "L":
            nx, ny = number(), number()
            x, y = (x + nx, y + ny) if relative else (nx, ny)
            polygon.append((x, y))
        elif kind == "H":
            nx = number()
            x = x + nx if relative else nx
            polygon.append((x, y))
        elif kind == "V":
            ny = number()
            y = y + ny if relative else ny
            polygon.append((x, y))
        elif kind == "A":
            rx, ry, rotation = number(), number(), number()
            large, sweep = number() != 0, number() != 0
            nx, ny = number(), number()
            if relative:
                nx, ny = x + nx, y + ny
            if rotation != 0 and rx != 0 and ry != 0:
                raise SvgError("only circular arcs are supported")
            _arc(polygon, (x, y), rx, ry, large, sweep, (nx, ny))
            x, y = nx, ny
        else:
            raise SvgError(f"unsupported path command {command!r}")
    if polygon:
        polygons.append(polygon)
    return tuple(polygons)


def _rounded_rect(x: float, y: float, w: float, h: float, r: float) -> Polygon:
    r = min(r, w / 2, h / 2)
    if r <= 0:
        return [(x, y), (x + w, y), (x + w, y + h), (x, y + h)]
    polygon: Polygon = [(x + r, y)]
    corners = (
        (x + w - r, y + r, -math.pi / 2),
        (x + w - r, y + h - r, 0.0),
        (x + r, y + h - r, math.pi / 2),
        (x + r, y + r, math.pi),
    )
    steps = CIRCLE_SEGMENTS // 4
    for cx, cy, a0 in corners:
        for k in range(steps + 1):
            a = a0 + (math.pi / 2) * k / steps
            polygon.append((cx + r * math.cos(a), cy + r * math.sin(a)))
    return polygon


def _circle(cx: float, cy: float, r: float) -> Polygon:
    return [
        (
            cx + r * math.cos(2 * math.pi * k / CIRCLE_SEGMENTS),
            cy + r * math.sin(2 * math.pi * k / CIRCLE_SEGMENTS),
        )
        for k in range(CIRCLE_SEGMENTS)
    ]


def parse_svg(text: str) -> Mark:
    root = ET.fromstring(text)
    box = [float(v) for v in root.attrib["viewBox"].split()]
    if box[0] != 0 or box[1] != 0 or box[2] != box[3]:
        raise SvgError("the viewBox must be a square at the origin")
    layers: list[Layer] = []
    for index, node in enumerate(root):
        tag = node.tag.removeprefix(SVG_NS)
        ident = node.attrib.get("id", f"layer{index}")
        fill = parse_color(node.attrib["fill"])
        rule = node.attrib.get("fill-rule", "nonzero")
        if rule not in ("evenodd", "nonzero"):
            raise SvgError(f"unsupported fill-rule {rule!r}")
        if tag == "rect":
            x = float(node.attrib.get("x", 0))
            y = float(node.attrib.get("y", 0))
            w, h = float(node.attrib["width"]), float(node.attrib["height"])
            polygons = (_rounded_rect(x, y, w, h, float(node.attrib.get("rx", 0))),)
            full = x == 0 and y == 0 and w == box[2] and h == box[3] and index == 0
        elif tag == "circle":
            polygons = (
                _circle(
                    float(node.attrib["cx"]),
                    float(node.attrib["cy"]),
                    float(node.attrib["r"]),
                ),
            )
            full = False
        elif tag == "path":
            polygons = parse_path(node.attrib["d"])
            full = False
        else:
            raise SvgError(f"unsupported element {tag}")
        layers.append(Layer(ident, fill, polygons, full, rule == "evenodd"))
    return Mark(box[2], tuple(layers))


def read_mark(path: Path) -> Mark:
    return parse_svg(path.read_text(encoding="utf-8"))


class Canvas:
    """RGBA pixels, straight alpha, 8 bits; row `bytearray`s."""

    def __init__(self, width: int, height: int) -> None:
        self.width = width
        self.height = height
        self.rows = [bytearray(width * 4) for _ in range(height)]

    def fill(self, color: Color) -> None:
        pixel = bytes((*color, 255))
        for row in self.rows:
            row[:] = pixel * self.width

    def paint(
        self,
        polygons: tuple[Polygon, ...],
        color: Color,
        scale: float,
        dx: float,
        dy: float,
        *,
        alpha: float = 1.0,
        erase: bool = False,
        evenodd: bool = False,
    ) -> None:
        """Paints [polygons] (user units) mapped by x*scale+dx, y*scale+dy, nonzero unless [evenodd]."""
        edges: list[tuple[float, float, float, float, int]] = []
        ymin, ymax = math.inf, -math.inf
        for polygon in polygons:
            n = len(polygon)
            for i in range(n):
                ax, ay = polygon[i]
                bx, by = polygon[(i + 1) % n]
                ax, ay, bx, by = ax * scale + dx, ay * scale + dy, bx * scale + dx, by * scale + dy
                if ay == by:
                    continue
                direction = 1
                if ay > by:
                    ax, ay, bx, by = bx, by, ax, ay
                    direction = -1
                edges.append((ax, ay, bx, by, direction))
                ymin, ymax = min(ymin, ay), max(ymax, by)
        if not edges:
            return
        first = max(0, math.floor(ymin))
        last = min(self.height - 1, math.ceil(ymax))
        by_row: dict[int, list[tuple[float, float, float, float, int]]] = {}
        for edge in edges:
            top = max(0, math.floor(edge[1]))
            bottom = min(self.height - 1, math.floor(edge[3]))
            for row in range(top, bottom + 1):
                by_row.setdefault(row, []).append(edge)
        width = self.width
        for row_index in range(first, last + 1):
            active = by_row.get(row_index)
            if not active:
                continue
            cover = [0.0] * (width + 2)
            diff = [0.0] * (width + 2)
            any_cover = False
            for sub in range(SUBROWS):
                y = row_index + (sub + 0.5) / SUBROWS
                crossings = sorted(
                    (ax + (y - ay) * (bx - ax) / (by - ay), direction)
                    for ax, ay, bx, by, direction in active
                    if ay <= y < by
                )
                winding = 0
                span_start = 0.0
                for crossing, direction in crossings:
                    was_inside = winding != 0
                    winding = 1 - winding if evenodd else winding + direction
                    if was_inside == (winding != 0):
                        continue
                    if not was_inside:
                        span_start = crossing
                        continue
                    a = min(max(span_start, 0.0), float(width))
                    b = min(max(crossing, 0.0), float(width))
                    if b <= a:
                        continue
                    any_cover = True
                    ia, ib = int(a), int(b)
                    if ia == ib:
                        cover[ia] += b - a
                    else:
                        cover[ia] += ia + 1 - a
                        cover[ib] += b - ib
                        diff[ia + 1] += 1.0
                        diff[ib] -= 1.0
            if not any_cover:
                continue
            row = self.rows[row_index]
            running = 0.0
            for x in range(width):
                running += diff[x]
                c = (cover[x] + running) / SUBROWS
                if c <= 0.0:
                    continue
                c = min(c, 1.0) * alpha
                o = x * 4
                if erase:
                    row[o + 3] = round(row[o + 3] * (1 - c))
                    continue
                da = row[o + 3] / 255
                oa = c + da * (1 - c)
                if oa <= 0:
                    continue
                for ch in range(3):
                    row[o + ch] = round((color[ch] * c + row[o + ch] * da * (1 - c)) / oa)
                row[o + 3] = round(oa * 255)

    def blit(self, other: "Canvas", x: int, y: int) -> None:
        """Composites [other] (straight alpha) onto this canvas with its corner at (x, y)."""
        for row in range(other.height):
            if not 0 <= y + row < self.height:
                continue
            src, dst = other.rows[row], self.rows[y + row]
            for col in range(other.width):
                if not 0 <= x + col < self.width:
                    continue
                a = src[col * 4 + 3] / 255
                if a == 0:
                    continue
                o = (x + col) * 4
                da = dst[o + 3] / 255
                oa = a + da * (1 - a)
                for ch in range(3):
                    dst[o + ch] = round((src[col * 4 + ch] * a + dst[o + ch] * da * (1 - a)) / oa)
                dst[o + 3] = round(oa * 255)

    def to_rgb(self, background: Color) -> "Image":
        """Composites onto [background] and drops alpha."""
        rows = []
        for row in self.rows:
            out = bytearray(self.width * 3)
            for x in range(self.width):
                a = row[x * 4 + 3] / 255
                for ch in range(3):
                    out[x * 3 + ch] = round(row[x * 4 + ch] * a + background[ch] * (1 - a))
            rows.append(bytes(out))
        return Image(self.width, self.height, 2, tuple(rows))

    def to_rgba(self) -> "Image":
        return Image(self.width, self.height, 6, tuple(bytes(r) for r in self.rows))


@dataclass(frozen=True)
class Image:
    """Decoded pixel rows of a PNG: color type 2 (RGB) or 6 (RGBA), 8 bits."""

    width: int
    height: int
    color_type: int
    rows: tuple[bytes, ...]

    @property
    def opaque(self) -> bool:
        return self.color_type == 2

    def encode(self) -> bytes:
        raw = b"".join(b"\x00" + row for row in self.rows)

        def chunk(kind: bytes, body: bytes) -> bytes:
            return (
                struct.pack(">I", len(body))
                + kind
                + body
                + struct.pack(">I", zlib.crc32(kind + body) & 0xFFFFFFFF)
            )

        header = struct.pack(">IIBBBBB", self.width, self.height, 8, self.color_type, 0, 0, 0)
        return (
            b"\x89PNG\r\n\x1a\n"
            + chunk(b"IHDR", header)
            + chunk(b"IDAT", zlib.compress(raw, 9))
            + chunk(b"IEND", b"")
        )


def decode_png(data: bytes) -> Image:
    """Decodes a PNG this module wrote (8-bit RGB or RGBA, filter 0); anything else is a ValueError."""
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError("not a PNG")
    position = 8
    header = None
    idat = b""
    while position < len(data):
        if position + 12 > len(data):
            raise ValueError("truncated PNG chunk")
        length, kind = struct.unpack(">I4s", data[position : position + 8])
        if position + 12 + length > len(data):
            raise ValueError("truncated PNG chunk")
        body = data[position + 8 : position + 8 + length]
        position += 12 + length
        if kind == b"IHDR":
            if len(body) != 13:
                raise ValueError("bad PNG header")
            header = struct.unpack(">IIBBBBB", body)
        elif kind == b"IDAT":
            idat += body
    if header is None:
        raise ValueError("no header")
    width, height, depth, color_type, compression, filter_method, interlace = header
    if compression != 0 or filter_method != 0 or interlace != 0:
        raise ValueError("unsupported PNG compression, filter or interlace method")
    if depth != 8 or color_type not in (2, 6):
        raise ValueError("unsupported PNG format")
    stride = width * (3 if color_type == 2 else 4)
    try:
        raw = zlib.decompress(idat)
    except zlib.error as error:
        raise ValueError(f"invalid PNG image data: {error}") from error
    if len(raw) != height * (stride + 1):
        raise ValueError("PNG image data does not match its header")
    rows = []
    for y in range(height):
        start = y * (stride + 1)
        if raw[start] != 0:
            raise ValueError("unsupported PNG filter")
        rows.append(raw[start + 1 : start + 1 + stride])
    return Image(width, height, color_type, tuple(rows))


def png_header(data: bytes) -> tuple[int, int, int]:
    """Width, height and color type from the IHDR of any PNG."""
    if data[:8] != b"\x89PNG\r\n\x1a\n" or data[12:16] != b"IHDR":
        raise ValueError("not a PNG")
    width, height = struct.unpack(">II", data[16:24])
    return width, height, data[25]
