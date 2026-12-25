import io
import shutil
import subprocess
import tempfile
from pathlib import Path
import unittest
from unittest.mock import Mock, patch

from scripts import bill


class ScanTest(unittest.TestCase):
    def test_correct_supplier_keeps_printed_phrase(self):
        image = b"\xff\xd8\xffscan"
        with patch("scripts.bill.recognize", return_value="\nWoter Co\nMeter service charge"), \
             patch("builtins.input", side_effect=["Water Co", "yes"]):
            scan = bill.review(image)
        self.assertEqual(scan.image, image)
        self.assertEqual(scan.name, "original.jpg")
        self.assertEqual(scan.text, "Supplier: Water Co\n\nWoter Co\nMeter service charge\n")

    def test_cancel_or_empty_scan(self):
        for text, answers in [("  \n", []), ("Water Co", ["", "no"])]:
            with patch("scripts.bill.recognize", return_value=text), \
                 patch("builtins.input", side_effect=answers), self.assertRaises(bill.Stop):
                bill.review(b"\xff\xd8\xffscan")

    def test_untrusted_text_cannot_control_terminal(self):
        with patch("scripts.bill.recognize", return_value="\x1b[2JUtility\u202e"), \
             patch("builtins.input", side_effect=["", "yes"]) as ask, \
             patch("builtins.print") as show:
            scan = bill.review(b"\xff\xd8\xffscan")
        for value in (str(show.call_args_list), str(ask.call_args_list), scan.text):
            self.assertNotIn("\x1b", value)
            self.assertNotIn("\u202e", value)

    def test_unsupported_image_never_runs_ocr(self):
        with patch("scripts.bill.subprocess.run") as run, self.assertRaises(bill.Stop):
            bill.review(b"not an image")
        run.assert_not_called()


class HomeTest(unittest.TestCase):
    def setUp(self):
        self.home = bill.Home("https://stube.example", "member", "secret", Path("test.key"))
        self.cipher = patch("scripts.bill.age", side_effect=lambda k, m, d: d)
        self.cipher.start()
        self.addCleanup(self.cipher.stop)
        self.scan = bill.Scan(b"unchanged", "original.jpg", "Supplier: Water\n\nMeter")
        self.http = self.enterContext(patch("scripts.bill.HTTPSConnection")).return_value
        self.response = self.http.getresponse.return_value
        self.response.length = None
        self.response.status = 201
        self.response.read.return_value = b""

    def test_private_pair(self):
        folder = self.home.save(self.scan)
        self.assertRegex(folder, r"^Bill-[a-f0-9]{32}$")
        start = "/dav/files/home/" + folder + "/"
        create, image, text = self.http.request.call_args_list
        self.assertEqual(create.args[:2], ("MKCOL", start))
        self.assertEqual(image.args[:3], ("PUT", start + "original.jpg.age", b"unchanged"))
        self.assertEqual(text.args[:3], ("PUT", start + "bill.txt.age", self.scan.text.encode()))
        for request in [image, text]:
            self.assertEqual(request.args[3]["If-None-Match"], "*")

    def test_failed_write_stops(self):
        for status in (301, 401, 403, 409):
            self.http.reset_mock()
            self.response.status = status
            with self.assertRaisesRegex(bill.Stop, str(status)):
                self.home.save(self.scan)
            self.assertEqual(self.http.request.call_count, 1)
        self.http.reset_mock()
        self.response.length = None
        self.response.status = 201
        self.http.getresponse.side_effect = [Mock(length=None, status=201, read=lambda _: b""), Mock(length=None, status=412)]
        with self.assertRaisesRegex(bill.Stop, "412"):
            self.home.save(self.scan)
        self.http.reset_mock()
        self.http.getresponse.side_effect = None
        self.http.request.side_effect = [None, TimeoutError()]
        with self.assertRaisesRegex(bill.Stop, "Bill-"):
            self.home.save(self.scan)
        self.assertEqual(self.http.request.call_count, 2)

    def test_refuse_unsafe_origin(self):
        for url in ("http://stube", "https://user@other", "https://host/share", "https://"):
            with self.assertRaises(bill.Stop):
                bill.Home(url, "member", "secret", Path("test.key"))

    def test_find_in_own_home(self):
        folder = "Bill-" + "0" * 32
        listing = f"""<multistatus xmlns="DAV:">
            <response><href>/dav/files/home/{folder}/</href></response>
            <response><href>https://elsewhere/{folder}/</href></response>
            <response><href>/dav/files/spaces/other/{folder}/</href></response>
            <response><href>/dav/files/home/Personal/</href></response>
        </multistatus>"""
        self.http.getresponse.side_effect = [
            Mock(length=None, status=207, read=lambda _: listing.encode()),
            Mock(length=None, status=200, read=lambda _: b"Supplier: Water\n\nMeter service\ncharge"),
            Mock(length=None, status=207, read=lambda _: b'<multistatus xmlns="DAV:"/>'),
        ]
        self.assertEqual(list(self.home.find("meter SERVICE charge")), [(folder, "Water")])
        self.assertEqual(list(self.home.find("meter SERVICE charge")), [])
        listing, transcript, other = self.http.request.call_args_list
        self.assertEqual(listing.args[:2], ("PROPFIND", "/dav/files/home/"))
        self.assertEqual(transcript.args[:2], ("GET", f"/dav/files/home/{folder}/bill.txt.age"))
        self.assertEqual(other.args, listing.args)

    def test_denied_listing_cannot_return_cached_results(self):
        self.response.status = 403
        with self.assertRaisesRegex(bill.Stop, "403"):
            list(self.home.find("meter"))

    def test_short_read(self):
        self.response.status = 207
        self.response.length = 100
        self.response.read.return_value = b'<multistatus xmlns="DAV:"/>'
        with self.assertRaisesRegex(bill.Stop, "Incomplete"):
            list(self.home.find("meter"))

    @unittest.skipUnless(shutil.which("age") and shutil.which("age-keygen"), "needs age")
    def test_shared_home_viewer_cannot_read_either_file(self):
        self.cipher.stop()
        with tempfile.TemporaryDirectory() as directory:
            owner, viewer = [Path(directory) / name for name in ("owner", "viewer")]
            for key in (owner, viewer):
                subprocess.run(["age-keygen", "-o", key], stderr=subprocess.DEVNULL, check=True)
            self.home.identity = owner
            self.home.save(self.scan)
            for request, clear in zip(self.http.request.call_args_list[1:],
                                      [self.scan.image, self.scan.text.encode()], strict=True):
                encrypted = request.args[2]
                self.assertNotIn(clear, encrypted)
                self.assertEqual(bill.age(owner, "-d", encrypted), clear)
                with self.assertRaises(bill.Stop):
                    bill.age(viewer, "-d", encrypted)

    def test_unreadable_transcript_preserves_matches(self):
        def decrypt(key, mode, data):
            if data == b"damaged":
                raise bill.Stop("cannot decrypt")
            return data

        with patch("scripts.bill.age", side_effect=decrypt):
            self.check_partial_search(b"damaged")

    def test_oversized_transcript_preserves_matches(self):
        self.check_partial_search(b"x" * (bill.MAX_TEXT + 4097))

    def check_partial_search(self, invalid):
        folders = ["Bill-" + digit * 32 for digit in "01"]
        entries = "".join(f"<response><href>/dav/files/home/{f}/</href></response>"
                          for f in folders)
        listing = f'<multistatus xmlns="DAV:">{entries}</multistatus>'.encode()
        good = b"Supplier: Water\n\nMeter service"
        for index in (0, 1):
            values = [invalid, invalid]
            values[index] = good
            self.http.getresponse.side_effect = [
                Mock(length=len(listing), status=207, read=lambda _: listing),
                *[Mock(length=len(data), status=200, read=Mock(return_value=data))
                  for data in values],
            ]
            with patch("sys.stderr", new_callable=io.StringIO) as errors:
                self.assertEqual(list(self.home.find("meter")), [(folders[index], "Water")])
                self.assertIn("incomplete", errors.getvalue())
