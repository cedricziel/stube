#!/usr/bin/env python3
"""Generate Hub and Photos launcher icons and launch images from the approved marks.

    python3 scripts/brand_export.py --review   # evidence sheets for both marks (never gated)
    python3 scripts/brand_export.py --check    # regenerate in memory and compare (read only)
    python3 scripts/brand_export.py --write    # write the app assets (gated by approval)

Sources: docs/design/photos-mark-candidate.svg and docs/design/stube-mark-candidate.svg.
Tool: scripts/brand_raster.py, standard library only, so the pixels do not
depend on an installed renderer. Output: the files listed by `native_assets()`.

Writing is refused, before any output path is opened, until `scripts/brand_assets.py` finds both
marks approved for small-size legibility and the monochrome silhouette against the exact source
bytes. Generated files are not edited by hand; `--check` fails when a committed file differs from
what the source produces.
"""

from __future__ import annotations

import json
import math
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from scripts.brand_assets import ApprovalError, require_approved_brand_assets  # noqa: E402
from scripts.brand_raster import Canvas, Color, Image, Mark, decode_png, read_mark  # noqa: E402

GENERATOR = "brand_export.py 1 (brand_raster.py, standard library)"
PHOTOS_SOURCE = Path("docs/design/photos-mark-candidate.svg")
STUBE_SOURCE = Path("docs/design/stube-mark-candidate.svg")
REVIEW_DIR = Path("docs/design/reviews")
APPS = Path("clients/apps")


def rgb(value: str) -> Color:
    return int(value[1:3], 16), int(value[3:5], 16), int(value[5:7], 16)


# The colours the sources are drawn in; a palette swaps them for another appearance.
SOURCE_COLORS = {"tile": rgb("#1b6b62"), "accent": rgb("#f0c171"), "light": rgb("#f7e7cc")}
# Day: the stove-glaze teal tile, lamp ochre and linen (docs/design/tokens.json).
DAY = dict(SOURCE_COLORS)
# Evening: warm brown-charcoal ground with the evening glow and ink.
EVENING = {"tile": rgb("#141210"), "accent": rgb("#e8b053"), "light": rgb("#f2ece4")}
# iOS "dark" icon: the evening glaze with the evening glow.
DARK_ICON = {"tile": rgb("#1d3632"), "accent": rgb("#e8b053"), "light": rgb("#f2ece4")}
# iOS "tinted" icon: grey values only; the system colours them.
TINTED = {"tile": rgb("#000000"), "accent": rgb("#b4b4b4"), "light": rgb("#ffffff")}

# How big the mark is where it sits alone on a ground or a launch canvas.
ICON_FILL = 0.62  # the longer side of the mark, as a share of a full-bleed icon
LAUNCH_EXTENT = 130.0  # the longer side of the mark on a launch image, in points
LAUNCH_POINTS = 288


def remap(color: Color, palette: dict[str, Color]) -> Color:
    for key, source in SOURCE_COLORS.items():
        if color == source:
            return palette[key]
    return color


def draw(
    canvas: Canvas,
    mark: Mark,
    scale: float,
    center: tuple[float, float],
    palette: dict[str, Color] | None = None,
    *,
    tile: bool = False,
    solid: bool = False,
    mono: Color | None = None,
) -> None:
    """Draws [mark] with its own centre (or, with [tile], the tile's centre) at [center].

    [solid] says the mark sits on an opaque ground, so its punch-outs are painted in the tile
    colour; otherwise they are erased and show whatever lies behind the canvas. A [mono] colour
    paints every layer in that one colour and always erases the punch-outs.
    """
    anchor = (mark.size / 2, mark.size / 2) if tile else mark.center
    dx, dy = center[0] - anchor[0] * scale, center[1] - anchor[1] * scale
    for layer in mark.layers:
        if layer.full_tile and not tile:
            continue
        if layer.is_cut and (mono is not None or not (solid or tile)):
            canvas.paint(layer.polygons, (0, 0, 0), scale, dx, dy, erase=True, evenodd=layer.evenodd)
            continue
        if mono is not None:
            color = mono
        else:
            color = remap(layer.fill, palette) if palette else layer.fill
        canvas.paint(layer.polygons, color, scale, dx, dy, evenodd=layer.evenodd)


def _circle_points(cx: float, cy: float, radius: float) -> list[tuple[float, float]]:
    return [
        (cx + radius * math.cos(2 * math.pi * k / 192), cy + radius * math.sin(2 * math.pi * k / 192))
        for k in range(192)
    ]


def full_bleed(mark: Mark, px: int, palette: dict[str, Color]) -> Image:
    """An opaque square: the tile colour edge to edge with the mark centred in it."""
    canvas = Canvas(px, px)
    canvas.fill(palette["tile"])
    draw(canvas, mark, ICON_FILL * px / mark.extent, (px / 2, px / 2), palette, solid=True)
    return canvas.to_rgb(palette["tile"])


def mark_on_transparent(
    mark: Mark,
    px: int,
    per_unit: float,
    palette: dict[str, Color] | None,
    mono: Color | None = None,
) -> Image:
    """The mark alone on a transparent [px] square, [per_unit] pixels to a mark unit."""
    canvas = Canvas(px, px)
    draw(canvas, mark, per_unit, (px / 2, px / 2), palette, mono=mono)
    return canvas.to_rgba()


# --- iOS ---------------------------------------------------------------------------------------

# Every slot of the icon catalog: (idiom, point size, scale, file name).
IOS_ICON_SLOTS = (
    ("iphone", "20x20", 2, "Icon-App-20x20@2x.png"),
    ("iphone", "20x20", 3, "Icon-App-20x20@3x.png"),
    ("iphone", "29x29", 1, "Icon-App-29x29@1x.png"),
    ("iphone", "29x29", 2, "Icon-App-29x29@2x.png"),
    ("iphone", "29x29", 3, "Icon-App-29x29@3x.png"),
    ("iphone", "40x40", 2, "Icon-App-40x40@2x.png"),
    ("iphone", "40x40", 3, "Icon-App-40x40@3x.png"),
    ("iphone", "60x60", 2, "Icon-App-60x60@2x.png"),
    ("iphone", "60x60", 3, "Icon-App-60x60@3x.png"),
    ("ipad", "20x20", 1, "Icon-App-20x20@1x.png"),
    ("ipad", "20x20", 2, "Icon-App-20x20@2x.png"),
    ("ipad", "29x29", 1, "Icon-App-29x29@1x.png"),
    ("ipad", "29x29", 2, "Icon-App-29x29@2x.png"),
    ("ipad", "40x40", 1, "Icon-App-40x40@1x.png"),
    ("ipad", "40x40", 2, "Icon-App-40x40@2x.png"),
    ("ipad", "76x76", 1, "Icon-App-76x76@1x.png"),
    ("ipad", "76x76", 2, "Icon-App-76x76@2x.png"),
    ("ipad", "83.5x83.5", 2, "Icon-App-83.5x83.5@2x.png"),
    ("ios-marketing", "1024x1024", 1, "Icon-App-1024x1024@1x.png"),
)
IOS_DARK_ICON = "Icon-App-1024x1024-dark.png"
IOS_TINTED_ICON = "Icon-App-1024x1024-tinted.png"
IOS_LAUNCH_SCALES = (1, 2, 3)

# Xcode's macOS AppIcon catalog uses these base/retina slots. Keep the same
# 62% safe area as the approved iOS and Android house mark.
MACOS_ICON_SLOTS = (
    (16, 1, "app_icon_16.png"),
    (16, 2, "app_icon_32.png"),
    (32, 1, "app_icon_32.png"),
    (32, 2, "app_icon_64.png"),
    (128, 1, "app_icon_128.png"),
    (128, 2, "app_icon_256.png"),
    (256, 1, "app_icon_256.png"),
    (256, 2, "app_icon_512.png"),
    (512, 1, "app_icon_512.png"),
    (512, 2, "app_icon_1024.png"),
)


def ios_icon_pixels(size: str, scale: int) -> int:
    return round(float(size.split("x")[0]) * scale)


def ios_contents_json() -> str:
    images: list[dict[str, object]] = [
        {"size": size, "idiom": idiom, "filename": name, "scale": f"{scale}x"}
        for idiom, size, scale, name in IOS_ICON_SLOTS
    ]
    universal = {"idiom": "universal", "platform": "ios", "size": "1024x1024"}
    images.append({**universal, "filename": IOS_ICON_SLOTS[-1][3]})
    for filename, appearance in ((IOS_DARK_ICON, "dark"), (IOS_TINTED_ICON, "tinted")):
        images.append(
            {
                **universal,
                "filename": filename,
                "appearances": [{"appearance": "luminosity", "value": appearance}],
            }
        )
    return _json({"images": images, "info": {"version": 1, "author": "xcode"}})


def launch_image_name(scale: int, dark: bool) -> str:
    suffix = "" if scale == 1 else f"@{scale}x"
    return f"LaunchImage{'-dark' if dark else ''}{suffix}.png"


def launch_image_json() -> str:
    images: list[dict[str, object]] = []
    for dark in (False, True):
        for scale in IOS_LAUNCH_SCALES:
            entry: dict[str, object] = {
                "idiom": "universal",
                "filename": launch_image_name(scale, dark),
                "scale": f"{scale}x",
            }
            if dark:
                entry["appearances"] = [{"appearance": "luminosity", "value": "dark"}]
            images.append(entry)
    return _json({"images": images, "info": {"version": 1, "author": "xcode"}})


def launch_color_json() -> str:
    def entry(color: Color, dark: bool) -> dict[str, object]:
        item: dict[str, object] = {
            "idiom": "universal",
            "color": {
                "color-space": "srgb",
                "components": {
                    "red": f"0x{color[0]:02X}",
                    "green": f"0x{color[1]:02X}",
                    "blue": f"0x{color[2]:02X}",
                    "alpha": "1.000",
                },
            },
        }
        if dark:
            item["appearances"] = [{"appearance": "luminosity", "value": "dark"}]
        return item

    colors = [entry(DAY["tile"], False), entry(EVENING["tile"], True)]
    return _json({"colors": colors, "info": {"version": 1, "author": "xcode"}})


def _json(value: object) -> str:
    return json.dumps(value, indent=2) + "\n"


def ios_assets(mark: Mark, catalog: Path) -> dict[Path, Image | bytes]:
    files: dict[Path, Image | bytes] = {}
    icons = catalog / "AppIcon.appiconset"
    for _, size, scale, name in IOS_ICON_SLOTS:
        files[icons / name] = full_bleed(mark, ios_icon_pixels(size, scale), DAY)
    files[icons / IOS_DARK_ICON] = full_bleed(mark, 1024, DARK_ICON)
    files[icons / IOS_TINTED_ICON] = full_bleed(mark, 1024, TINTED)
    files[icons / "Contents.json"] = ios_contents_json().encode()

    launch = catalog / "LaunchImage.imageset"
    per_point = LAUNCH_EXTENT / mark.extent
    for dark, palette in ((False, DAY), (True, EVENING)):
        for scale in IOS_LAUNCH_SCALES:
            files[launch / launch_image_name(scale, dark)] = mark_on_transparent(
                mark, LAUNCH_POINTS * scale, per_point * scale, palette
            )
    files[launch / "Contents.json"] = launch_image_json().encode()
    files[catalog / "LaunchBackground.colorset" / "Contents.json"] = launch_color_json().encode()
    return files


def macos_contents_json() -> str:
    images = [
        {
            "size": f"{size}x{size}",
            "idiom": "mac",
            "filename": name,
            "scale": f"{scale}x",
        }
        for size, scale, name in MACOS_ICON_SLOTS
    ]
    return _json({"images": images, "info": {"version": 1, "author": "xcode"}})


def macos_assets(mark: Mark, catalog: Path) -> dict[Path, Image | bytes]:
    icons = catalog / "AppIcon.appiconset"
    files: dict[Path, Image | bytes] = {
        icons / name: full_bleed(mark, size * scale, DAY)
        for size, scale, name in MACOS_ICON_SLOTS
    }
    files[icons / "Contents.json"] = macos_contents_json().encode()
    return files


# --- Android -----------------------------------------------------------------------------------

ANDROID_DENSITIES = (("mdpi", 1.0), ("hdpi", 1.5), ("xhdpi", 2.0), ("xxhdpi", 3.0), ("xxxhdpi", 4.0))
LEGACY_DP = 48
ADAPTIVE_DP = 108
ADAPTIVE_RADIUS_DP = 31.0  # inside the 33 dp circle every launcher mask keeps
ROUND_FILL = 0.85  # the mark's share of the circle on a legacy round icon


def tile_icon(mark: Mark, px: int, shape: str) -> Image:
    """A legacy launcher icon: the source tile as a rounded square, or a circle of its colour."""
    canvas = Canvas(px, px)
    scale = px / mark.size
    if shape == "round":
        canvas.paint((_circle_points(mark.size / 2, mark.size / 2, mark.size / 2),), DAY["tile"], scale, 0, 0)
        draw(canvas, mark, scale * ROUND_FILL, (px / 2, px / 2), DAY, solid=True)
    else:
        draw(canvas, mark, scale, (px / 2, px / 2), None, tile=True)
    return canvas.to_rgba()


def android_assets(mark: Mark, resources: Path) -> dict[Path, Image | bytes]:
    files: dict[Path, Image | bytes] = {}
    adaptive_per_unit = ADAPTIVE_RADIUS_DP / mark.radius
    launch_per_unit = LAUNCH_EXTENT / mark.extent
    for density, factor in ANDROID_DENSITIES:
        legacy = round(LEGACY_DP * factor)
        folder = resources / f"mipmap-{density}"
        files[folder / "ic_launcher.png"] = tile_icon(mark, legacy, "square")
        files[folder / "ic_launcher_round.png"] = tile_icon(mark, legacy, "round")
        adaptive = round(ADAPTIVE_DP * factor)
        files[folder / "ic_launcher_foreground.png"] = mark_on_transparent(
            mark, adaptive, adaptive_per_unit * factor, DAY
        )
        files[folder / "ic_launcher_monochrome.png"] = mark_on_transparent(
            mark, adaptive, adaptive_per_unit * factor, None, mono=(0, 0, 0)
        )
        launch = round(LAUNCH_POINTS * factor)
        files[resources / f"drawable-{density}" / "launch_mark.png"] = mark_on_transparent(
            mark, launch, launch_per_unit * factor, DAY
        )
        files[resources / f"drawable-night-{density}" / "launch_mark.png"] = mark_on_transparent(
            mark, launch, launch_per_unit * factor, EVENING
        )
    return files


def web_assets(root: Path) -> dict[Path, Image | bytes]:
    """The shell's favicon, PNG fallback, touch icon and source mark."""
    mark = read_mark(root / STUBE_SOURCE)
    public = Path("web/shell/public")
    return {
        public / "favicon.svg": (root / STUBE_SOURCE).read_bytes(),
        public / "favicon.png": full_bleed(mark, 64, DAY),
        public / "apple-touch-icon.png": full_bleed(mark, 180, DAY),
        public / "stube-mark.svg": (root / STUBE_SOURCE).read_bytes(),
    }


def native_assets(root: Path) -> dict[Path, Image | bytes]:
    """Hub and Photos use the same platform slots with distinct approved marks."""
    files: dict[Path, Image | bytes] = {}
    for app, source in (("general", STUBE_SOURCE), ("photos", PHOTOS_SOURCE)):
        mark = read_mark(root / source)
        files.update(ios_assets(mark, APPS / app / "ios/Runner/Assets.xcassets"))
        files.update(android_assets(mark, APPS / app / "android/app/src/main/res"))
        if app == "general":
            files.update(macos_assets(mark, APPS / app / "macos/Runner/Assets.xcassets"))
    files.update(web_assets(root))
    return files


# --- Review sheets -----------------------------------------------------------------------------

PAPER = rgb("#f2ece4")
EVENING_PAPER = rgb("#1f1b18")
SMALL_SIZES = (16, 20, 29, 32, 40, 48, 60, 76, 120)
MONO_SIZES = (24, 32, 48, 72, 96)
GAP = 16


def _band(sheet: Canvas, top: int, height: int, color: Color) -> None:
    for row in range(top, top + height):
        sheet.rows[row][:] = bytes((*color, 255)) * sheet.width


def _silhouette(sheet: Canvas, mark: Mark, size: int, per_unit: float, x: int, y: int, ink: Color) -> None:
    """One-colour [mark] centred in a [size] square at (x, y), punch-outs erased first."""
    layer = Canvas(size, size)
    draw(layer, mark, per_unit, (size / 2, size / 2), None, mono=ink)
    sheet.blit(layer, x, y)


def small_size_sheet(mark: Mark) -> Image:
    """The mark on its tile at launcher and toolbar sizes, on a light and a dark ground."""
    width = GAP + sum(size + GAP for size in SMALL_SIZES)
    row = 120 + 2 * GAP
    sheet = Canvas(width, 2 * row + 256 + 2 * GAP)
    sheet.fill(PAPER)
    _band(sheet, row, row, EVENING_PAPER)
    x = GAP
    for size in SMALL_SIZES:
        for top in (0, row):
            draw(sheet, mark, size / mark.size, (x + size / 2, top + row / 2), None, tile=True)
        x += size + GAP
    draw(sheet, mark, 256 / mark.size, (GAP + 128, 2 * row + GAP + 128), None, tile=True)
    draw(sheet, mark, 128 / mark.size, (2 * GAP + 256 + 64, 2 * row + GAP + 128), None, tile=True)
    return sheet.to_rgb(PAPER)


def monochrome_sheet(mark: Mark) -> Image:
    """The silhouette in one colour: black on light, white on dark, and as an Android themed icon."""
    row = 108 + 2 * GAP
    width = GAP + sum(size + GAP for size in MONO_SIZES) + 3 * (108 + GAP)
    sheet = Canvas(width, 2 * row)
    sheet.fill(PAPER)
    _band(sheet, row, row, EVENING_PAPER)
    x = GAP
    for size in MONO_SIZES:
        per_unit = size * 0.9 / mark.extent
        _silhouette(sheet, mark, size, per_unit, x, row // 2 - size // 2, (0, 0, 0))
        _silhouette(sheet, mark, size, per_unit, x, row + row // 2 - size // 2, (255, 255, 255))
        x += size + GAP
    for size in (48, 72, 108):
        for top, back, ink in (
            (0, rgb("#d8eae5"), rgb("#155b53")),
            (row, rgb("#1d3632"), rgb("#8fd5c9")),
        ):
            disc = Canvas(108, 108)
            _circle(disc, 54, 54, size / 2, back)
            _silhouette(disc, mark, 108, size / 108 * 31 / mark.radius, 0, 0, ink)
            sheet.blit(disc, x, top + row // 2 - 54)
        x += 108 + GAP
    return sheet.to_rgb(PAPER)


def _circle(canvas: Canvas, cx: float, cy: float, radius: float, color: Color) -> None:
    canvas.paint((_circle_points(cx, cy, radius),), color, 1.0, 0.0, 0.0)


def appearances_sheet(mark: Mark) -> Image:
    """The Photos iOS icon in its three appearances at 180, 120 and 60 pixels."""
    sizes = (180, 120, 60)
    sheet = Canvas(GAP + 3 * (180 + GAP), GAP + sum(sizes) + len(sizes) * GAP)
    sheet.fill(PAPER)
    y = GAP
    for size in sizes:
        x = GAP
        for palette in (DAY, DARK_ICON, TINTED):
            icon = full_bleed(mark, size, palette)
            for row in range(size):
                sheet.rows[y + row][x * 4 : (x + size) * 4] = b"".join(
                    icon.rows[row][i * 3 : i * 3 + 3] + b"\xff" for i in range(size)
                )
            x += 180 + GAP
        y += size + GAP
    return sheet.to_rgb(PAPER)


def review_files(root: Path) -> dict[Path, Image]:
    photos = read_mark(root / PHOTOS_SOURCE)
    stube = read_mark(root / STUBE_SOURCE)
    return {
        REVIEW_DIR / "stube-small-size.png": small_size_sheet(stube),
        REVIEW_DIR / "stube-monochrome.png": monochrome_sheet(stube),
        REVIEW_DIR / "photos-small-size.png": small_size_sheet(photos),
        REVIEW_DIR / "photos-monochrome.png": monochrome_sheet(photos),
        REVIEW_DIR / "photos-ios-appearances.png": appearances_sheet(photos),
    }


# --- Commands ----------------------------------------------------------------------------------


def _bytes_of(content: Image | bytes) -> bytes:
    return content if isinstance(content, bytes) else content.encode()


def write_files(root: Path, files: dict[Path, Image] | dict[Path, Image | bytes]) -> None:
    for relative, content in files.items():
        target = root / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(_bytes_of(content))


def export_approved(root: Path) -> list[Path]:
    """Writes the app assets, after the approval check and before any output path is opened."""
    require_approved_brand_assets(root)
    files = native_assets(root)
    write_files(root, files)
    return sorted(files)


def differs(path: Path, content: Image | bytes) -> bool:
    """Whether the file at [path] is missing or not what regeneration produces.

    Text is compared byte for byte. A PNG is compared by its decoded pixels, because the compressed
    stream depends on the installed zlib while the pixels do not; a PNG that cannot be decoded
    differs.
    """
    if not path.is_file():
        return True
    committed = path.read_bytes()
    if isinstance(content, bytes):
        return committed != content
    try:
        return decode_png(committed) != content
    except ValueError:
        return True


def stale_files(root: Path) -> list[Path]:
    """Paths whose committed content differs from regeneration (pixels for PNGs, bytes otherwise)."""
    return [
        relative
        for relative, content in native_assets(root).items()
        if differs(root / relative, content)
    ]


def main(argv: list[str]) -> int:
    root = Path(__file__).resolve().parents[1]
    if argv == ["--review"]:
        files = review_files(root)
        write_files(root, files)
        print(f"Wrote {len(files)} review sheets to {REVIEW_DIR}")
        return 0
    if argv == ["--check"]:
        stale = stale_files(root)
        for path in stale:
            print(f"stale: {path}", file=sys.stderr)
        if stale:
            print(f"{len(stale)} generated files differ; regenerate with --write", file=sys.stderr)
            return 1
        print(f"Generated Hub and Photos assets are current ({GENERATOR}).")
        return 0
    if argv == ["--write"]:
        try:
            written = export_approved(root)
        except ApprovalError as error:
            print(f"Brand export blocked: {error}", file=sys.stderr)
            return 1
        print(f"Wrote {len(written)} files ({GENERATOR}).")
        return 0
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
