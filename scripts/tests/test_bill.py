import unittest
from unittest.mock import patch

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
