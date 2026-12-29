#!/usr/bin/env python3
"""Regenerates the PDF fixtures of the PDF text search tests (synthetic content only).

    python3 make.py             # needs qpdf for the encrypted files, pdftoppm for the scans
    python3 make.py --set DIR   # writes the wider set the OCR measurements use

text.pdf        a text layer: "Zaunpfosten" and a sentence around it
umlauts.pdf     German umlauts and sharp s in a non-embedded standard font (WinAnsi)
hyphen.pdf      a word hyphenated at the end of a line: Nebenkosten- / abrechnung
scan.pdf        one page that is only an image: no text layer
protected.pdf   needs a password to open
owner-open.pdf      encrypted, opens without a password, everything allowed
owner-nocopy.pdf    encrypted, opens without a password, copying denied
owner-scan.pdf      a scanned letter, encrypted like owner-open.pdf
scan-letter.pdf     a scanned German letter, "Zaunpfosten" among its printed words
scan-sideways.pdf   the same letter scanned lying on its side
scan-english.pdf    a scanned English statement
scan-tilted-25.pdf  the letter lying 2.5 degrees crooked
scan-tilted-40.pdf  the letter lying 4 degrees crooked the other way

    python3 make.py --photos DIR    # needs ffmpeg as well

writes the letter to DIR as a phone photographs it: 1-straight.jpg evenly lit, 2-shaded.jpg
darker towards one corner and with noise, 3-skewed.jpg taken from an angle. letter-photos.pdf
is what Files makes of the three (web/test/letter-pdf.test.ts):

    LETTER_PHOTOS=DIR pnpm exec vitest run --project files letter-pdf
"""
import math
import os
import random
import subprocess
import sys
import tempfile
import zlib


def pdf(objects):
    out = bytearray(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n")
    offsets = []
    for number, body in enumerate(objects, start=1):
        offsets.append(len(out))
        out += b"%d 0 obj\n" % number + body + b"\nendobj\n"
    xref = len(out)
    out += b"xref\n0 %d\n0000000000 65535 f \n" % (len(objects) + 1)
    for offset in offsets:
        out += b"%010d 00000 n \n" % offset
    out += b"trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (len(objects) + 1, xref)
    return bytes(out)


def stream(data, extra=b""):
    return b"<< /Length %d %s>>\nstream\n" % (len(data), extra) + data + b"\nendstream"


def text_page(lines):
    content = b"BT /F1 12 Tf 14 TL 72 720 Td\n"
    for line in lines:
        content += b"(" + line + b") Tj T*\n"
    content += b"ET"
    return pdf(
        [
            b"<< /Type /Catalog /Pages 2 0 R >>",
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R "
            b"/Resources << /Font << /F1 5 0 R >> >> >>",
            stream(content),
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
        ]
    )


def scan_page():
    image = bytes([0x20, 0xC0] * (16 * 16 // 2))  # 16 x 16 grey pixels, no text anywhere
    content = b"q 200 0 0 200 100 500 cm /Im1 Do Q"
    return pdf(
        [
            b"<< /Type /Catalog /Pages 2 0 R >>",
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R "
            b"/Resources << /XObject << /Im1 5 0 R >> >> >>",
            stream(content),
            stream(
                image,
                b"/Type /XObject /Subtype /Image /Width 16 /Height 16 "
                b"/ColorSpace /DeviceGray /BitsPerComponent 8 ",
            ),
        ]
    )


# A scanned page is a picture of printed text: the text below is typeset, rasterized with
# `pdftoppm` and stored as the only content of a page, so the result holds no text layer.

LETTER = [
    b"Stadtwerke Musterdorf, Lindenweg 3, 12345 Musterdorf",
    b"",
    b"Rechnung Nr. 4711 vom 3. Mai",
    b"",
    b"Sehr geehrte Frau Beispiel,",
    b"",
    b"der alte Zaunpfosten an der Einfahrt wurde ersetzt.",
    b"Bitte \\374berweisen Sie den Betrag bis Ende Juni.",
    b"Die Z\\344hlernummer lautet 998877.",
    b"Die Nebenkostenabrechnung folgt im Herbst.",
    b"",
    b"Position                          Menge      Betrag",
    b"Material und Zement               4          48,00",
    b"Arbeitszeit                       3          126,00",
    b"Anfahrt                           1          18,00",
    b"",
    b"Mit freundlichen Gr\\374\\337en",
    b"Ihre Stadtwerke",
]

STATEMENT = [
    b"Harbour Savings Cooperative",
    b"",
    b"Annual statement for the garden allotment",
    b"",
    b"Dear member,",
    b"",
    b"your contribution for the orchard was received in March.",
    b"The remaining balance carries forward to the next season.",
    b"Please keep this letter with your household records.",
    b"",
    b"Opening balance                   120.00",
    b"Membership contribution            45.00",
    b"Closing balance                   165.00",
    b"",
    b"Kind regards,",
    b"The treasurer",
]


def typeset(lines, tilt):
    """An A4 text page, turned by `tilt` degrees around its middle."""
    angle = math.radians(tilt)
    cos, sin = math.cos(angle), math.sin(angle)
    x, y = 297.5, 421
    turn = b"%.5f %.5f %.5f %.5f %.3f %.3f cm\n" % (
        cos, sin, -sin, cos, x - cos * x + sin * y, y - sin * x - cos * y
    )
    content = b"q\n" + turn + b"BT /F1 12 Tf 18 TL 60 760 Td\n"
    for line in lines:
        content += b"(" + line + b") Tj T*\n"
    content += b"ET Q"
    return pdf(
        [
            b"<< /Type /Catalog /Pages 2 0 R >>",
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R "
            b"/Resources << /Font << /F1 5 0 R >> >> >>",
            stream(content),
            b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
        ]
    )


def rasterize(document):
    """The first page of `document` as (width, height, grey bytes) at 150 dpi."""
    with tempfile.TemporaryDirectory() as directory:
        source, prefix = os.path.join(directory, "page.pdf"), os.path.join(directory, "page")
        with open(source, "wb") as file:
            file.write(document)
        program = os.environ.get("PDFTOPPM", "pdftoppm")
        subprocess.run([program, "-q", "-gray", "-r", "150", "-singlefile", source, prefix], check=True)
        with open(prefix + ".pgm", "rb") as file:
            magic, size, maximum, pixels = file.read().split(b"\n", 3)
    assert magic == b"P5" and maximum == b"255"
    width, height = map(int, size.split())
    return width, height, pixels


def image_scan(width, height, pixels):
    """A one-page PDF whose only content is this picture, filling an A4 page."""
    box = (595, 842) if width <= height else (842, 595)
    content = b"q %d 0 0 %d 0 0 cm /Im1 Do Q" % box
    return pdf(
        [
            b"<< /Type /Catalog /Pages 2 0 R >>",
            b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 %d %d] /Contents 4 0 R " % box
            + b"/Resources << /XObject << /Im1 5 0 R >> >> >>",
            stream(content),
            stream(
                zlib.compress(pixels, 9),
                b"/Type /XObject /Subtype /Image /Width %d /Height %d " % (width, height)
                + b"/ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode ",
            ),
        ]
    )


def scanned(lines, tilt=0, quarter_turns=0, noise=0):
    width, height, pixels = rasterize(typeset(lines, tilt))
    for _ in range(quarter_turns):  # a quarter turn to the right
        pixels = b"".join(pixels[x::width][::-1] for x in range(width))
        width, height = height, width
    if noise:
        seeded = random.Random(4711)
        pixels = bytes(min(255, max(0, p + seeded.randint(-noise, noise))) for p in pixels)
    return image_scan(width, height, pixels)


def photograph(name, filters):
    """Writes the letter through ffmpeg's `filters` as a JPEG of a phone picture's kind."""
    width, height, pixels = rasterize(typeset(LETTER, 0))
    subprocess.run(
        [os.environ.get("FFMPEG", "ffmpeg"), "-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "gray"]
        + ["-s", "%dx%d" % (width, height), "-i", "-", "-vf", filters + ",format=yuvj420p"]
        + ["-frames:v", "1", "-map_metadata", "-1", "-fflags", "+bitexact", "-flags:v", "+bitexact"]
        + ["-q:v", "8", name],
        input=pixels,
        check=True,
    )


if sys.argv[1:2] == ["--photos"]:
    os.makedirs(sys.argv[2], exist_ok=True)
    paper = "format=gray,lutyuv=y=val*0.82+20"
    shade = "geq=lum='lum(X,Y)*(1-0.55*(X/W+Y/H)/2)':cb=128:cr=128,noise=alls=8:all_seed=4711"
    skew = "perspective=x0=70:y0=50:x1=W-20:y1=10:x2=10:y2=H-30:x3=W-90:y3=H-70:sense=destination"
    photograph(os.path.join(sys.argv[2], "1-straight.jpg"), paper)
    photograph(os.path.join(sys.argv[2], "2-shaded.jpg"), paper + "," + shade)
    photograph(os.path.join(sys.argv[2], "3-skewed.jpg"), paper + "," + skew)
    sys.exit()

if sys.argv[1:2] == ["--set"]:
    target = sys.argv[2]
    os.makedirs(target, exist_ok=True)
    pages = {"letter": LETTER, "statement": STATEMENT}
    for name, lines in pages.items():
        for label, options in {
            "straight": {},
            "sideways": {"quarter_turns": 1},
            "upside-down": {"quarter_turns": 2},
            "noisy": {"noise": 60},
            "tilt+1.0": {"tilt": 1.0},
            "tilt-2.5": {"tilt": -2.5},
            "tilt+4.0": {"tilt": 4.0},
        }.items():
            with open(os.path.join(target, f"{name}.{label}.pdf"), "wb") as file:
                file.write(scanned(lines, **options))
    sys.exit()

open("scan-letter.pdf", "wb").write(scanned(LETTER))
open("scan-sideways.pdf", "wb").write(scanned(LETTER, quarter_turns=1))
open("scan-english.pdf", "wb").write(scanned(STATEMENT))
open("scan-tilted-25.pdf", "wb").write(scanned(LETTER, tilt=2.5))
open("scan-tilted-40.pdf", "wb").write(scanned(LETTER, tilt=-4.0))

open("text.pdf", "wb").write(
    text_page([b"Rechnung Nr. 4711", b"Der Zaunpfosten im Garten wurde ersetzt.", b"Betrag 120 Euro"])
)
open("umlauts.pdf", "wb").write(
    text_page([b"Gr\\374\\337e aus K\\366ln", b"Die \\304nderung der Pr\\374fung betrifft \\334bung und \\326l"])
)
open("hyphen.pdf", "wb").write(
    text_page([b"Die Nebenkosten-", b"abrechnung kommt im Mai.", b"Die E-", b"Mail kommt nicht."])
)
open("scan.pdf", "wb").write(scan_page())
def encrypt(name, plain, user_password, *restrictions):
    open("plain-for-protection.pdf", "wb").write(plain)
    subprocess.run(
        ["qpdf", "--encrypt", user_password, "owner-pw-4711", "256", *restrictions]
        + ["--", "plain-for-protection.pdf", name],
        check=True,
    )
    os.remove("plain-for-protection.pdf")


secret = text_page([b"Geheimer Satz Kaution 4711"])
encrypt("protected.pdf", secret, "user-pw-4711")
encrypt("owner-open.pdf", secret, "")
encrypt("owner-nocopy.pdf", secret, "", "--extract=n")
encrypt("owner-scan.pdf", scanned(LETTER), "")
