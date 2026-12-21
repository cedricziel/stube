#!/usr/bin/env python3
"""Generate the Photos launcher icons and launch images from the reviewed Photos mark.

    python3 scripts/brand_export.py --review          # evidence sheets for both marks (never gated)
    python3 scripts/brand_export.py --check           # regenerate in memory and compare (read only)
    python3 scripts/brand_export.py --write           # write the app assets (gated by approval)

Source:  docs/design/photos-mark-candidate.svg (the Stube mark is only drawn for review).
Tool:    scripts/brand_raster.py, standard library only; no machine-specific renderer.
Output:  the Photos iOS asset catalog and Android resources listed by `photos_assets()`.

Writing is refused, before any output path is opened, until `scripts/brand_assets.py` finds both
marks approved for small-size legibility and the monochrome silhouette. Generated files are not
edited by hand; `--check` fails when a committed file differs from what the source produces.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from scripts.brand_assets import ApprovalError, require_approved_brand_assets
from scripts.brand_raster import (
    Canvas,
    Image,
    Mark,
    decode_png,
    read_mark,
)

GENERATOR = "brand_export.py 1 (brand_raster.py, standard library)"
PHOTOS_SOURCE = Path("docs/design/photos-mark-candidate.svg")
STUBE_SOURCE = Path("docs/design/stube-mark.svg")
REVIEW_DIR = Path("docs/design/reviews")
IOS = Path("clients/apps/photos/ios/Runner/Assets.xcassets")
ANDROID = Path("clients/apps/photos/android/app/src/main/res")

# The arch and its base sit centred on (32, 35) in the 64 unit mark, not on the tile's centre.
CENTER = (32.0, 35.0)

Color = tuple[int, int, int]


def rgb(value: str) -> Color:
    return int(value[1:3], 16), int(value[3:5], 16), int(value[5:7], 16)


# Day: the stove-glaze teal tile, lamp ochre and linen from docs/design/tokens.json.
DAY = {"tile": rgb("#1b6b62"), "arch": rgb("#f0c171"), "light": rgb("#f7e7cc")}
# Evening: warm brown-charcoal ground, evening glow and ink.
EVENING = {"tile": rgb("#141210"), "arch": rgb("#e8b053"), "light": rgb("#f2ece4")}
# iOS "dark" icon: the evening glaze with the evening glow.
DARK_ICON = {"tile": rgb("#1d3632"), "arch": rgb("#e8b053"), "light": rgb("#f2ece4")}
# iOS "tinted" icon: grey values only; the system colours them.
TINTED = {"tile": rgb("#000000"), "arch": rgb("#b4b4b4"), "light": rgb("#ffffff")}

LIGHT_ROLES = ("sun", "horizon", "sill")


def fill_for(layer_id: str, palette: dict[str, Color], original: Color) -> Color:
    if layer_id == "tile":
        return palette["tile"]
    if layer_id == "arch":
        return palette["arch"]
    if layer_id in LIGHT_ROLES:
        return palette["light"]
    return original


def draw(
    canvas: Canvas,
    mark: Mark,
    scale: float,
    center: tuple[float, float],
    palette: dict[str, Color] | None = None,
    *,
    tile: bool = False,
    mono: Color | None = None,
) -> None:
    """Draws [mark] with its (32, 35) point at [center], or with the whole tile centred on it."""
    anchor = (32.0, 32.0) if tile else CENTER
    dx = center[0] - anchor[0] * scale
    dy = center[1] - anchor[1] * scale
    for layer in mark.layers:
        if layer.full_tile and not tile:
            continue
        if mono is not None:
            color = mono
        elif palette is not None:
            color = fill_for(layer.ident, palette, layer.fill)
        else:
            color = layer.fill
        canvas.paint(layer.polygons, color, scale, dx, dy)


def full_bleed(mark: Mark, px: int, palette: dict[str, Color]) -> Image:
    """An opaque square: the tile colour edge to edge with the mark at its tile proportions."""
    canvas = Canvas(px, px)
    canvas.fill(palette["tile"])
    draw(canvas, mark, px / mark.size, (px / 2, px / 2), palette)
    return canvas.to_rgb(palette["tile"])


def mark_on_transparent(
    mark: Mark, px: int, per_unit: float, palette: dict[str, Color] | None, mono: Color | None = None
) -> Image:
    """The mark alone on a transparent square [px] wide, [per_unit] pixels per mark unit."""
    canvas = Canvas(px, px)
    draw(canvas, mark, per_unit, (px / 2, px / 2), palette, mono=mono)
    return canvas.to_rgba()


def tile_icon(mark: Mark, px: int, shape: str) -> Image:
    """A legacy Android launcher icon: the Day tile as a rounded square (the source) or a circle."""
    canvas = Canvas(px, px)
    scale = px / mark.size
    if shape == "round":
        circle = _circle_polygon(32.0, 32.0, 32.0)
        canvas.paint((circle,), DAY["tile"], scale, 0, 0)
        draw(canvas, mark, scale, (px / 2, px / 2), DAY)
    else:
        for layer in mark.layers:
            canvas.paint(layer.polygons, layer.fill, scale, 0, 0)
    return canvas.to_rgba()


def _circle_polygon(cx: float, cy: float, r: float) -> list[tuple[float, float]]:
    import math

    return [
        (cx + r * math.cos(2 * math.pi * k / 192), cy + r * math.sin(2 * math.pi * k / 192))
        for k in range(192)
    ]


# --- Photos platform assets --------------------------------------------------------------------

# Every slot of the iOS icon catalog: (idiom, point size, scale, file name).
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
IOS_LAUNCH_POINTS = 288
IOS_LAUNCH_SCALES = (1, 2, 3)
ANDROID_DENSITIES = (("mdpi", 1.0), ("hdpi", 1.5), ("xhdpi", 2.0), ("xxhdpi", 3.0), ("xxxhdpi", 4.0))
ANDROID_LEGACY_DP = 48
ANDROID_ADAPTIVE_DP = 108
ANDROID_LAUNCH_DP = 288
# Mark size on the launch canvas and in the adaptive foreground, in dp per mark unit.
LAUNCH_PER_UNIT = 3.3
ADAPTIVE_PER_UNIT = 1.2


def pixel_size(points: float, scale: float) -> int:
    return round(points * scale)


def ios_contents_json() -> str:
    images: list[dict[str, object]] = []
    for idiom, size, scale, name in IOS_ICON_SLOTS:
        images.append({"size": size, "idiom": idiom, "filename": name, "scale": f"{scale}x"})
    images.append(
        {"idiom": "universal", "platform": "ios", "size": "1024x1024", "filename": IOS_ICON_SLOTS[-1][3]}
    )
    images.append(
        {
            "idiom": "universal",
            "platform": "ios",
            "size": "1024x1024",
            "filename": IOS_DARK_ICON,
            "appearances": [{"appearance": "luminosity", "value": "dark"}],
        }
    )
    images.append(
        {
            "idiom": "universal",
            "platform": "ios",
            "size": "1024x1024",
            "filename": IOS_TINTED_ICON,
            "appearances": [{"appearance": "luminosity", "value": "tinted"}],
        }
    )
    return json.dumps({"images": images, "info": {"version": 1, "author": "xcode"}}, indent=2) + "\n"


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
    return json.dumps({"images": images, "info": {"version": 1, "author": "xcode"}}, indent=2) + "\n"


def launch_image_name(scale: int, dark: bool) -> str:
    suffix = "" if scale == 1 else f"@{scale}x"
    return f"LaunchImage{'-dark' if dark else ''}{suffix}.png"


def _component(value: int) -> str:
    return f"0x{value:02X}"


def launch_color_json() -> str:
    def entry(color: Color, dark: bool) -> dict[str, object]:
        item: dict[str, object] = {
            "idiom": "universal",
            "color": {
                "color-space": "srgb",
                "components": {
                    "red": _component(color[0]),
                    "green": _component(color[1]),
                    "blue": _component(color[2]),
                    "alpha": "1.000",
                },
            },
        }
        if dark:
            item["appearances"] = [{"appearance": "luminosity", "value": "dark"}]
        return item

    colors = [entry(DAY["tile"], False), entry(EVENING["tile"], True)]
    return json.dumps({"colors": colors, "info": {"version": 1, "author": "xcode"}}, indent=2) + "\n"


def photos_assets(root: Path) -> dict[Path, Image | bytes]:
    """Every generated Photos file by path from the repository root."""
    mark = read_mark(root / PHOTOS_SOURCE)
    files: dict[Path, Image | bytes] = {}

    icons = IOS / "AppIcon.appiconset"
    for _, size, scale, name in IOS_ICON_SLOTS:
        points = float(size.split("x")[0])
        files[icons / name] = full_bleed(mark, pixel_size(points, scale), DAY)
    files[icons / IOS_DARK_ICON] = full_bleed(mark, 1024, DARK_ICON)
    files[icons / IOS_TINTED_ICON] = full_bleed(mark, 1024, TINTED)
    files[icons / "Contents.json"] = ios_contents_json().encode()

    launch = IOS / "LaunchImage.imageset"
    for dark, palette in ((False, DAY), (True, EVENING)):
        for scale in IOS_LAUNCH_SCALES:
            px = IOS_LAUNCH_POINTS * scale
            files[launch / launch_image_name(scale, dark)] = mark_on_transparent(
                mark, px, LAUNCH_PER_UNIT * scale, palette
            )
    files[launch / "Contents.json"] = launch_image_json().encode()
    files[IOS / "LaunchBackground.colorset" / "Contents.json"] = launch_color_json().encode()

    for density, factor in ANDROID_DENSITIES:
        legacy = round(ANDROID_LEGACY_DP * factor)
        files[ANDROID / f"mipmap-{density}" / "ic_launcher.png"] = tile_icon(mark, legacy, "square")
        files[ANDROID / f"mipmap-{density}" / "ic_launcher_round.png"] = tile_icon(mark, legacy, "round")
        adaptive = round(ANDROID_ADAPTIVE_DP * factor)
        per_unit = ADAPTIVE_PER_UNIT * factor
        files[ANDROID / f"mipmap-{density}" / "ic_launcher_foreground.png"] = mark_on_transparent(
            mark, adaptive, per_unit, DAY
        )
        files[ANDROID / f"mipmap-{density}" / "ic_launcher_monochrome.png"] = mark_on_transparent(
            mark, adaptive, per_unit, None, mono=(0, 0, 0)
        )
        launch_px = round(ANDROID_LAUNCH_DP * factor)
        files[ANDROID / f"drawable-{density}" / "launch_mark.png"] = mark_on_transparent(
            mark, launch_px, LAUNCH_PER_UNIT * factor, DAY
        )
        files[ANDROID / f"drawable-night-{density}" / "launch_mark.png"] = mark_on_transparent(
            mark, launch_px, LAUNCH_PER_UNIT * factor, EVENING
        )
    return files


# --- Review sheets -----------------------------------------------------------------------------

PAPER = rgb("#f2ece4")
EVENING_PAPER = rgb("#1f1b18")
SMALL_SIZES = (16, 20, 29, 32, 40, 48, 60, 76, 120)
MONO_SIZES = (24, 32, 48, 72, 96)


def _sheet(width: int, height: int, background: Color) -> Canvas:
    canvas = Canvas(width, height)
    canvas.fill(background)
    return canvas


def small_size_sheet(mark: Mark) -> Image:
    """The mark at launcher and toolbar sizes on a light and a dark ground, then large."""
    gap = 16
    width = gap + sum(size + gap for size in SMALL_SIZES)
    sheet = _sheet(width, 4 * gap + 2 * 120 + 256 + gap, PAPER)
    dark = Canvas(width, gap + 120 + gap)
    dark.fill(EVENING_PAPER)
    for row in range(len(dark.rows)):
        sheet.rows[2 * gap + 120 + row] = dark.rows[row]
    x = gap
    for size in SMALL_SIZES:
        draw(sheet, mark, size / mark.size, (x + size / 2, gap + 60), None, tile=True)
        draw(sheet, mark, size / mark.size, (x + size / 2, 2 * gap + 120 + gap + 60), None, tile=True)
        x += size + gap
    big_y = 3 * gap + 2 * 120 + gap
    draw(sheet, mark, 256 / mark.size, (gap + 128, big_y + 128 - gap), None, tile=True)
    draw(sheet, mark, 128 / mark.size, (gap + 256 + gap + 64, big_y + 128 - gap), None, tile=True)
    return sheet.to_rgb(PAPER)


def monochrome_sheet(mark: Mark) -> Image:
    """The silhouette in one colour: black on light, white on dark, and as an Android themed icon."""
    gap = 16
    width = gap + sum(size + gap for size in MONO_SIZES) + 3 * (108 + gap)
    sheet = _sheet(width, 3 * gap + 2 * 108, PAPER)
    dark = Canvas(width, gap + 108 + gap)
    dark.fill(EVENING_PAPER)
    for row in range(len(dark.rows)):
        sheet.rows[gap + 108 + row] = dark.rows[row]
    x = gap
    for size in MONO_SIZES:
        draw(sheet, mark, size / mark.size * 1.6, (x + size / 2, gap + 54), None, mono=(0, 0, 0))
        draw(
            sheet,
            mark,
            size / mark.size * 1.6,
            (x + size / 2, 2 * gap + 108 + 54),
            None,
            mono=(255, 255, 255),
        )
        x += size + gap
    themed_back, themed_ink = rgb("#d8eae5"), rgb("#155b53")
    for index in range(3):
        size = (48, 72, 108)[index]
        cx, cy = x + 54, gap + 54
        circle = _circle_polygon(0.0, 0.0, size / 2)
        sheet.paint((circle,), themed_back, 1.0, cx, cy)
        draw(sheet, mark, size / 108 * ADAPTIVE_PER_UNIT, (cx, cy), None, mono=themed_ink)
        evening_back, evening_ink = rgb("#1d3632"), rgb("#8fd5c9")
        cy2 = 2 * gap + 108 + 54
        sheet.paint((circle,), evening_back, 1.0, cx, cy2)
        draw(sheet, mark, size / 108 * ADAPTIVE_PER_UNIT, (cx, cy2), None, mono=evening_ink)
        x += 108 + gap
    return sheet.to_rgb(PAPER)


def appearances_sheet(mark: Mark) -> Image:
    """The Photos iOS icon in its three appearances at home-screen and settings sizes."""
    gap = 16
    sizes = (180, 120, 60)
    width = gap + 3 * (180 + gap)
    sheet = _sheet(width, gap + sum(sizes) + len(sizes) * gap, PAPER)
    y = gap
    for size in sizes:
        x = gap
        for palette in (DAY, DARK_ICON, TINTED):
            icon = full_bleed(mark, size, palette)
            for row in range(size):
                sheet.rows[y + row][x * 4 : (x + size) * 4] = b"".join(
                    icon.rows[row][i * 3 : i * 3 + 3] + b"\xff" for i in range(size)
                )
            x += 180 + gap
        y += size + gap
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


def write_files(root: Path, files: dict[Path, Image | bytes]) -> None:
    for relative, content in files.items():
        target = root / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(_bytes_of(content))


def export_approved(root: Path) -> list[Path]:
    """Writes the app assets, after the approval check and before any output path is opened."""
    require_approved_brand_assets(root)
    files = photos_assets(root)
    write_files(root, files)
    return sorted(files)


def stale_files(root: Path) -> list[Path]:
    """Paths whose committed content differs from regeneration (pixels for PNGs, bytes otherwise)."""
    stale = []
    for relative, content in photos_assets(root).items():
        path = root / relative
        if not path.is_file():
            stale.append(relative)
            continue
        committed = path.read_bytes()
        if isinstance(content, bytes):
            same = committed == content
        else:
            try:
                same = decode_png(committed) == content
            except ValueError:
                same = False
        if not same:
            stale.append(relative)
    return stale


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
        print(f"Generated Photos assets are current ({GENERATOR}).")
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
