#!/usr/bin/env python3
"""Regenerates the PDF fixtures of the PDF text search tests (synthetic content only).

    python3 make.py        # needs qpdf for protected.pdf

text.pdf        a text layer: "Zaunpfosten" and a sentence around it
umlauts.pdf     German umlauts and sharp s in a non-embedded standard font (WinAnsi)
hyphen.pdf      a word hyphenated at the end of a line: Nebenkosten- / abrechnung
scan.pdf        one page that is only an image: no text layer
protected.pdf   needs a password to open
"""
import subprocess
import sys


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
open("plain-for-protection.pdf", "wb").write(text_page([b"Geheimer Satz Kaution 4711"]))
subprocess.run(
    ["qpdf", "--encrypt", "user-pw-4711", "owner-pw-4711", "256", "--", "plain-for-protection.pdf", "protected.pdf"],
    check=True,
)
import os

os.remove("plain-for-protection.pdf")
