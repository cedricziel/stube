import unittest
from unittest.mock import patch
from xml.sax.saxutils import escape

from trial import Source, Stop, preview


def listing(*rows):
    xml = '<multistatus xmlns="DAV:">'
    for path, kind in rows:
        meta = {'folder': '<resourcetype><collection/></resourcetype>',
                'file': '<resourcetype/><getcontentlength>12</getcontentlength>',
                'unknown': '<resourcetype/>'}[kind]
        xml += (f'<response><href>{escape(path)}</href><propstat><prop>{meta}</prop>'
                '<status>HTTP/1.1 200 OK</status></propstat></response>')
    return (xml + '</multistatus>').encode()


ROOT = '/remote.php/dav/files/member/Holiday/'


class Preview(unittest.TestCase):
    def setUp(self):
        self.source = Source('https://old.test' + ROOT, 'member', 'secret')

    def test_preview_stays_inside_selected_folder(self):
        for href in ['https://evil.test/dav/Holiday/a', '/dav/Holiday2/a',
                     ROOT + '%2e%2e', ROOT + 'a%2fb', ROOT + 'a%255Cb',
                     ROOT + 'a?query', ROOT + 'a/b', '//evil.test/dav/Holiday/a']:
            with self.subTest(href=href), patch.object(self.source, 'properties',
                    return_value=listing((ROOT, 'folder'), (href, 'folder'))) as read:
                with self.assertRaises(Stop):
                    self.source.scan()
                read.assert_called_once()

    @patch('trial.HTTPSConnection')
    def test_denied_source_never_exposes_credentials(self, connect):
        for status in (301, 401, 403):
            connect.return_value.getresponse.return_value.status = status
            with self.assertRaisesRegex(Stop, 'Nextcloud') as error:
                self.source.scan()
            self.assertNotIn('secret', str(error.exception))
            self.assertEqual(connect.return_value.request.call_args.args[:2],
                             ('PROPFIND', ROOT))
        self.assertEqual(connect.call_count, 3)

    def test_preview_marks_unknown_space_and_unreadable_subtrees(self):
        data = listing((ROOT, 'folder'), (ROOT + 'a', 'unknown'),
                       (ROOT + 'Closed/', 'folder'), (ROOT + 'b', 'file'),
                       (ROOT + 'B', 'file'), (ROOT + 'ok', 'file'))
        with patch.object(self.source, 'properties', side_effect=[data, Stop('403')]):
            rows = self.source.scan()
        with patch('builtins.print') as output:
            preview(rows, 'Trial', {'account': {'limit_bytes': None}, 'household': None})
        report = str(output.call_args_list)
        for word in ('unknown', 'Closed', '403', 'collision', '36', 'shares', 'versions'):
            self.assertIn(word, report)

    def test_cancel_leaves_both_libraries_intact(self):
        from trial import run
        with patch.object(self.source, 'properties', return_value=listing((ROOT, 'folder'))), \
                patch('builtins.input', return_value='no'), patch('builtins.print'), \
                patch('trial.Stube.get', side_effect=[
                    {'account_id': 'member', 'household_id': 'family', 'scopes': ['core:read', 'core:write', 'files:read', 'files:write']},
                    {'account': {'limit_bytes': None}, 'household': None}
                ]) as get, patch('trial.HTTPSConnection') as connect:
            run(self.source, 'https://new.test', 'token', 'Trial')
            self.assertEqual(get.call_count, 2)
            connect.assert_not_called()

    def test_refuses_non_file_collections(self):
        for path in ('trashbin/member/trash', 'versions/member/versions', 'files/member/'):
            with self.assertRaises(Stop):
                Source('https://old.test/remote.php/dav/' + path, 'member', 'secret')

    def test_nested_dav_denial_and_incomplete_response(self):
        data = listing((ROOT, 'folder'), (ROOT + 'Closed/', 'folder'))
        denied = (f'<multistatus xmlns="DAV:"><response><href>{ROOT}Closed/</href>'
                  '<status>HTTP/1.1 403 Forbidden</status></response></multistatus>').encode()
        with patch.object(self.source, 'properties', side_effect=[data, denied]):
            self.assertIn('unreadable', self.source.scan()[1].gap)
        for invalid in [data.replace(b'multistatus', b'other'),
                        denied.replace(b'<status>', b'<href>extra</href><status>')]:
            with patch.object(self.source, 'properties', side_effect=[data, invalid]), self.assertRaises(Stop):
                self.source.scan()

    def test_stube_denial_and_capacity(self):
        from trial import Stube
        with patch('trial.HTTPSConnection') as connect:
            connect.return_value.getresponse.return_value.status = 403
            with self.assertRaisesRegex(Stop, 'Stube 403'):
                Stube('https://new.test', 'secret').get('me/session')
        with patch('builtins.print') as output:
            preview([], 'Trial', {'account': {'limit_bytes': 150, 'used_bytes': 20,
                    'reserved_bytes': 7}, 'household': None})
            output.assert_any_call('account', 'available bytes', 123)
