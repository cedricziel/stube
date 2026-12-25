import io
import unittest
from unittest.mock import patch

from blake3 import blake3

from trial import Entry, Source, Stop, Stube, transfer

DATE = '2025-01-02T03:04:05+00:00'
ROWS = [Entry((), True), Entry(('Empty',), True),
        Entry(('One',), False, 3, DATE, '"first"'),
        Entry(('Two',), False, 3, DATE)]

def gid(name, kind='folder'):
    tail = blake3(name.encode()).hexdigest()[:12]
    return f'stube:files:{kind}:01900000-0000-7000-8000-{tail}'


HOME = gid('home')


class Reply(io.BytesIO):
    def __init__(self, data, status=200, **headers):
        super().__init__(data)
        self.status = status
        self.headers = headers


class Trial(unittest.TestCase):
    def setUp(self):
        self.items = {HOME: {'id': HOME, 'kind': 'folder'}}
        self.created = {}
        self.reads = []
        self.uploads = []
        self.data = {'One': b'abc', 'Two': b'def'}
        self.denied = self.shared = self.lost = self.disconnect = None
        self.support = True
        self.full = self.corrupt = self.malformed = False
        self.source = Source('https://old.test/remote.php/dav/files/me/Holiday', 'me', 'pw')
        self.dest = Stube('https://new.test', 'token')
        self.dest.client = 'original'
        self.patch = patch('trial.HTTPSConnection', side_effect=self.connection)
        self.patch.start()
        self.addCleanup(self.patch.stop)

    def connection(self, host, timeout):
        import json
        from unittest.mock import Mock
        conn = Mock()

        def request(method, path, body=None, headers=None):
            leaf = path.split('/')[-1].split('?')[0]
            if host == 'old.test':
                self.assertEqual(method, 'GET')
                self.assertTrue(headers['Authorization'].startswith('Basic '))
                self.reads.append(leaf)
                result = Reply(self.data[leaf], ETag='"first"')
                if self.disconnect == leaf:
                    result.read = Mock(side_effect=[b'a', OSError()])
                if self.denied == leaf:
                    result = Reply(b'', 403)
            else:
                self.assertEqual(headers['Authorization'], 'Bearer token')
                status = 200
                response_headers = {}
                if path == '/api/files/v1/spaces':
                    obj = {'items': [{'kind': 'home', 'root': HOME}]}
                elif path.startswith('/api/files/v1/nodes/'):
                    self.assertIn('private_home_only=true', path)
                    if self.support:
                        response_headers['Stube-Private-Home'] = 'true'
                    obj = next(i for i in self.items.values() if i['id'].endswith(':' + leaf))
                    if self.shared == obj.get('name', 'home'):
                        status = 403
                elif path.endswith('/children'):
                    parent = path.split('/')[-2]
                    obj = {'items': [i for i in self.items.values()
                                     if i.get('parent', '').endswith(':' + parent)]}
                elif path == '/api/v1/uploads':
                    self.assertEqual(headers['Upload-Complete'], '?1')
                    data = b''.join(body)
                    self.uploads.append(data)
                    obj = {'blake3': blake3(data).hexdigest(), 'size': len(data)}
                    status = 507 if self.full else 201
                else:
                    self.assertIn(path, ['/api/files/v1/files', '/api/files/v1/folders'])
                    self.assertEqual(method, 'POST')
                    payload = json.loads(body)
                    self.assertTrue(payload['private_home_only'])
                    name = payload['name']
                    op = headers['Idempotency-Key']
                    kind = 'folder' if path.endswith('folders') else 'file'
                    status = 201
                    obj = {'id': gid(name,kind), 'kind': kind, 'name': name,
                               'parent': payload['parent'], 'blake3': payload.get('blob'),
                               'size': 3, 'modified_at': payload.get('modified_at'), 'available': True}
                    if op in self.created:
                        self.assertEqual(self.created[op], obj)
                    elif name == self.denied:
                        status = 403
                    elif obj['id'] in self.items:
                        status = 409
                    else:
                        self.created[op] = obj
                        self.items[obj['id']] = obj.copy()
                        if self.corrupt and kind == 'file':
                            self.items[obj['id']]['blake3'] = '00' * 32
                        if self.lost == name:
                            raise OSError()
                    if self.malformed:
                        obj = {'id': None}
                result = Reply(json.dumps(obj).encode(), status, **response_headers)
            conn.getresponse.return_value = result
        conn.request.side_effect = request
        return conn

    def copy(self):
        return transfer(self.source, self.dest, ROWS, 'Trial')

    def test_holiday_copy_keeps_dates_and_empty_folders(self):
        self.copy()
        self.assertIn(gid('Empty'), self.items)
        self.assertEqual(self.items[gid('One','file')]['modified_at'], DATE)
        self.assertEqual(self.uploads, [b'abc', b'def'])
        self.assertEqual(self.reads.count('Two'), 2)
        self.assertEqual(len(self.created), 4)

    def test_conflict_never_overwrites(self):
        self.items[gid('Trial')] = {'id': gid('Trial')}
        with self.assertRaisesRegex(Stop, '409'):
            self.copy()
        self.assertFalse(self.reads)

    def test_denied_write_stops_copy(self):
        self.denied = 'Empty'
        with self.assertRaisesRegex(Stop, '403'):
            self.copy()
        self.assertFalse(self.reads)

    def test_old_server_cannot_ignore_guard(self):
        self.support = False
        with self.assertRaises(Stop):
            self.copy()
        self.assertFalse(self.created)

    def test_changed_source_or_wrong_hash_blocks_success(self):
        self.data['One'] = b'changed'
        with self.assertRaises(Stop):
            self.copy()
        self.assertNotIn(gid('One','file'), self.items)

    def restart(self, book):
        from trial import checkpoint
        with checkpoint(book, ROWS, 'Trial') as state:
            return transfer(self.source, self.dest, ROWS, 'Trial', state)

    def test_resume_after_disconnect_or_full_quota(self):
        from pathlib import Path
        from tempfile import TemporaryDirectory
        with TemporaryDirectory() as tmp:
            book = Path(tmp) / 'record'
            self.disconnect = 'Two'
            with self.assertRaises(OSError):
                self.restart(book)
            self.assertEqual(self.uploads, [b'abc'])
            self.assertNotIn('secret', book.read_text())
            self.assertEqual(book.stat().st_mode & 0o777, 0o600)
            self.disconnect = None
            self.restart(book)
            self.assertEqual(self.uploads, [b'abc', b'def'])
            self.assertEqual(len(self.items), 5)

    def test_lost_create_reply_reuses_key(self):
        from pathlib import Path
        from tempfile import TemporaryDirectory
        with TemporaryDirectory() as tmp:
            book = Path(tmp) / 'record'
            self.lost = 'One'
            with self.assertRaises(OSError):
                self.restart(book)
            self.restart(book)
            self.assertEqual(len(self.created), 4)
            self.assertEqual(self.uploads, [b'abc', b'def'])

    def test_revoked_access_stops_resume(self):
        from pathlib import Path
        from tempfile import TemporaryDirectory
        with TemporaryDirectory() as tmp:
            book = Path(tmp) / 'record'
            self.disconnect = 'Two'
            with self.assertRaises(OSError):
                self.restart(book)
            self.disconnect = None
            self.shared = 'Trial'
            with self.assertRaisesRegex(Stop, '403'):
                self.restart(book)
            self.shared = None
            self.denied = 'One'
            with self.assertRaisesRegex(Stop, 'Nextcloud 403'):
                self.restart(book)
            self.assertEqual(self.uploads, [b'abc'])

    def test_switching_households_hides_receipt(self):
        from trial import record_path
        one = record_path(self.source, self.dest, 'member', 'first', 'Trial')
        two = record_path(self.source, self.dest, 'member', 'second', 'Trial')
        self.assertNotEqual(one, two)
        self.assertNotIn('Trial', one.name)

    def test_quota_retry_keeps_existing_folders(self):
        from pathlib import Path
        from tempfile import TemporaryDirectory
        with TemporaryDirectory() as tmp:
            book = Path(tmp) / 'record'
            self.full = True
            with self.assertRaisesRegex(Stop, '507'):
                self.restart(book)
            self.full = False
            self.restart(book)
            self.assertEqual(len(self.items), 5)

    def test_wrong_hash_refuses_verification(self):
        self.corrupt = True
        with self.assertRaisesRegex(Stop, 'mismatch'):
            self.copy()
        self.assertNotIn('Two', self.reads)

    def test_forget_only_discards_local_progress(self):
        from pathlib import Path
        from tempfile import TemporaryDirectory

        from trial import checkpoint
        with TemporaryDirectory() as tmp:
            book = Path(tmp) / 'record'
            self.restart(book)
            with checkpoint(book, ROWS, 'Trial', forget=True):
                pass
            self.assertFalse(book.exists())
            self.assertEqual(len(self.items), 5)

    def test_expired_reply_never_recreates_a_moved_item(self):
        from pathlib import Path
        from tempfile import TemporaryDirectory
        with TemporaryDirectory() as tmp:
            book = Path(tmp) / 'record'
            self.lost = 'Trial'
            with patch('trial.time.time',return_value=1), self.assertRaises(OSError):
                self.restart(book)
            self.items.pop(gid('Trial'))
            with self.assertRaisesRegex(Stop, 'uncertain'):
                self.restart(book)
            self.assertEqual(len(self.items), 1)

    def test_change_during_confirmation_prevents_first_write(self):
        from trial import run
        with patch.object(self.source, 'scan', side_effect=[ROWS, ROWS[:-1]]), \
                patch('builtins.input', return_value='COPY'), patch('builtins.print'), \
                patch('trial.Stube.get', side_effect=[
                    {'account_id': 'member', 'household_id': 'family',
                     'scopes':['core:read','core:write','files:read','files:write']},
                    {'account': {'limit_bytes': None}, 'household': None}
                ]), self.assertRaisesRegex(Stop, 'changed'):
            run(self.source,'https://new.test','token','Trial')
        self.assertFalse(self.created)

    def test_missing_read_scope_never_opens_source(self):
        from trial import run
        with patch.object(self.source, 'scan') as scan, patch('trial.Stube.get', return_value={
                'account_id':'member','household_id':'family','scopes':['core:read','core:write','files:write']
        }), self.assertRaisesRegex(Stop, 'Stube'):
            run(self.source,'https://new.test','token','Trial')
        scan.assert_not_called()

    def test_uncertain_reply_cannot_replay_under_rotated_client(self):
        from pathlib import Path
        from tempfile import TemporaryDirectory
        with TemporaryDirectory() as tmp:
            book = Path(tmp) / 'record'
            self.lost = 'Trial'
            with self.assertRaises(OSError):
                self.restart(book)
            self.items.pop(gid('Trial'))
            self.dest.client = 'replacement'
            self.lost = None
            with self.assertRaisesRegex(Stop, 'client'):
                self.restart(book)
            self.assertEqual(len(self.items), 1)

    def test_malformed_success_keeps_pending_key(self):
        from pathlib import Path
        from tempfile import TemporaryDirectory
        with TemporaryDirectory() as tmp:
            book = Path(tmp) / 'record'
            self.malformed = True
            with self.assertRaisesRegex(Stop, 'identity'):
                self.restart(book)
            self.malformed = False
            self.restart(book)
            self.assertEqual(len(self.created), 4)
