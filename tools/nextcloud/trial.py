# /// script
# requires-python = ">=3.11"
# dependencies = ["defusedxml==0.7.1", "blake3==1.0.12"]
# ///
"""Preview one Nextcloud WebDAV folder and verify a private copy from the member's computer."""

import base64
import fcntl
import json
import os
import re
import stat
import sys
import time
import unicodedata
import warnings
from collections import Counter, deque
from contextlib import closing, contextmanager
from dataclasses import dataclass
from datetime import datetime
from email.utils import parsedate_to_datetime
from getpass import GetPassWarning, getpass
from http.client import HTTPException, HTTPSConnection
from pathlib import Path
from tempfile import NamedTemporaryFile
from urllib.parse import quote, unquote, urlsplit
from uuid import uuid4
from xml.etree.ElementTree import ParseError

from blake3 import blake3
from defusedxml.ElementTree import fromstring


class Stop(Exception):
    pass


def location(url):
    if any(c.isspace() or ord(c) < 32 for c in url) or any(c in url for c in '?#\\'):
        raise Stop('Use a plain HTTPS URL without credentials, query or fragment.')
    parts = urlsplit(url)
    if parts.scheme != 'https' or not parts.hostname or parts.username is not None:
        raise Stop('Use HTTPS without embedded credentials.')
    return parts.netloc, segments(parts.path)


def segments(path):
    if path in ('', '/'):
        return ()
    if not path.startswith('/') or re.search('%(?![a-fA-F0-9]{2})', path):
        raise Stop('Ambiguous Nextcloud path.')
    result = tuple(unquote(s, errors='strict') for s in path[1:].removesuffix('/').split('/'))
    for part in result:
        if (part in ('', '.', '..') or '/' in part or '\\' in part
                or re.search('%[a-fA-F0-9]{2}', part)
                or any(unicodedata.category(c) == 'Cc' for c in part)):
            raise Stop('Ambiguous Nextcloud path.')
    return result


def normalized(name):
    return unicodedata.normalize('NFC', name)


def key(name):
    return normalized(normalized(name).casefold())


def supported(name):
    return (name.strip() == name and name not in ('', '.', '..')
            and len(normalized(name).encode()) <= 255
            and not any(c in '/\\' or unicodedata.category(c) == 'Cc' for c in name))


@dataclass
class Entry:
    path: tuple
    folder: bool
    size: int | None = None
    date: str | None = None
    etag: str | None = None
    gap: str = ''


def entry(response, path):
    props = {}
    for propstat in response.findall('{DAV:}propstat'):
        if propstat.findtext('{DAV:}status', '').split()[1:2] == ['200']:
            for prop in propstat.findall('{DAV:}prop/*'):
                props[prop.tag] = prop
    kind = props.get('{DAV:}resourcetype')
    if kind is None or any(c.tag != '{DAV:}collection' for c in kind):
        return Entry(path, False, gap='unreadable or unsupported resource')
    row = Entry(path, len(kind) > 0)
    if not row.folder:
        length = props.get('{DAV:}getcontentlength')
        if length is not None and (length.text or '').isascii() and (length.text or '').isdigit():
            row.size = int(length.text)
        if (etag := props.get('{DAV:}getetag')) is not None:
            row.etag = etag.text
        if (date := props.get('{DAV:}getlastmodified')) is not None:
            try:
                instant = parsedate_to_datetime(date.text or '')
                if instant.tzinfo:
                    row.date = instant.isoformat()
            except (TypeError, ValueError, OverflowError):
                pass
    return row


class Source:
    def __init__(self, url, user, password):
        self.host, self.root = location(url)
        if (not user or ':' in user or 'remote.php' not in self.root
                or self.root[self.root.index('remote.php'):][:4] != ('remote.php', 'dav', 'files', user)
                or len(self.root) <= self.root.index('remote.php') + 4):
            raise Stop('Choose one Nextcloud folder and enter your account name.')
        self.user = user
        self.auth = 'Basic ' + base64.b64encode(f'{user}:{password}'.encode()).decode()

    def properties(self, path):
        body = (b'<propfind xmlns="DAV:"><prop><resourcetype/><getcontentlength/>'
                b'<getlastmodified/><getetag/></prop></propfind>')
        conn = HTTPSConnection(self.host, timeout=30)
        try:
            target = '/' + '/'.join(map(quote, self.root + path)) + '/'
            conn.request('PROPFIND', target, body, {'Depth': '1',
                         'Authorization': self.auth, 'Content-Type': 'application/xml'})
            response = conn.getresponse()
            if response.status != 207:
                raise Stop(f'Nextcloud {response.status}. Check the folder and sign in again.')
            data = response.read(16 * 1024 * 1024 + 1)
            if len(data) > 16 * 1024 * 1024:
                raise Stop('Nextcloud folder listing too large. Choose a smaller folder.')
            return data
        finally:
            conn.close()

    def scan(self):
        rows = [Entry((), True)]
        pending = deque(rows)
        while pending:
            parent = pending.popleft()
            try:
                data = self.properties(parent.path)
            except Stop as error:
                if not parent.path:
                    raise
                parent.gap = str(error)
                continue
            children = []
            seen = set()
            prefix = self.root + parent.path
            doc = fromstring(data, forbid_dtd=True)
            if doc.tag != '{DAV:}multistatus' or doc.find('{DAV:}error') is not None:
                raise Stop('Incomplete Nextcloud listing.')
            for response in doc.findall('{DAV:}response'):
                if len(response.findall('{DAV:}href')) != 1:
                    raise Stop('Ambiguous Nextcloud response.')
                href = response.findtext('{DAV:}href') or ''
                host, parts = location('https://' + self.host + href if href.startswith('/') else href)
                if (host != self.host or parts[:len(prefix)] != prefix
                        or len(parts) > len(prefix) + 1 or parts in seen):
                    raise Stop('Nextcloud returned an ambiguous or out-of-folder path.')
                seen.add(parts)
                row = entry(response, parts[len(self.root):])
                if parts == prefix:
                    if not row.folder and parent.path:
                        parent.gap = 'unreadable subtree'
                    elif not row.folder:
                        raise Stop('Nextcloud refused folder access. Sign in again.')
                else:
                    children.append(row)
            if prefix not in seen:
                raise Stop('Incomplete Nextcloud listing. Preview again.')
            if parent.gap:
                continue
            counts = Counter(key(row.path[-1]) for row in children)
            for row in sorted(children, key=lambda r: r.path):
                if not supported(row.path[-1]) or len(row.path) >= 32:
                    row.gap = 'unsupported name or depth'
                elif counts[key(row.path[-1])] > 1:
                    row.gap = 'name collision'
                if row.folder and not row.gap:
                    pending.append(row)
                rows.append(row)
        return rows


    def read(self, row, digest):
        target = '/' + '/'.join(map(quote, self.root + row.path))
        conn = HTTPSConnection(self.host, timeout=60)
        headers = {'Authorization': self.auth}
        if row.etag and re.fullmatch(r'"[!#-~]*"', row.etag):
            headers['If-Match'] = row.etag
        try:
            conn.request('GET', target, headers=headers)
            response = conn.getresponse()
            if response.status != 200:
                raise Stop(f'Nextcloud {response.status}. Sign in or preview again.')
            if 'If-Match' in headers and response.headers.get('ETag') != row.etag:
                raise Stop('Nextcloud validator changed. Preview again.')
            total = 0
            while chunk := response.read(256 * 1024):
                total += len(chunk)
                if row.size is not None and total > row.size:
                    raise Stop('Nextcloud file grew. Preview again.')
                digest.update(chunk)
                yield chunk
            if (row.size is not None and total != row.size) or getattr(response, 'length', 0):
                raise Stop('Incomplete Nextcloud read. Preview again.')
        finally:
            conn.close()

    def verify(self, row, expected):
        digest = blake3()
        for _ in self.read(row, digest):
            pass
        if digest.hexdigest() != expected:
            raise Stop('Source changed. Keep both copies and preview again.')


class Stube:
    def __init__(self, url, token):
        self.host, path = location(url)
        if path:
            raise Stop('Enter the Stube server origin only.')
        self.auth = 'Bearer ' + token
        self.client = None

    def request(self, method, path, body=None, headers=None, private=False):
        conn = HTTPSConnection(self.host, timeout=60)
        try:
            conn.request(method, '/api/' + path, body=body,
                         headers={'Authorization': self.auth, **(headers or {})})
            response = conn.getresponse()
            if response.status not in (200, 201):
                action = {409: 'Name taken or operation pending. Check Files before retrying.',
                          507: 'Free space and resume.',
                          403: 'Check scopes and sharing. Earlier copies may now be visible. '
                               'Sign in again or choose a fresh private destination.',
                          404: 'Check access and saved paths before resuming.'}
                raise Stop(f'Stube {response.status}. ' +
                           action.get(response.status, 'Check access and sign in again.'))
            if private and response.headers.get('Stube-Private-Home') != 'true':
                raise Stop('No privacy confirmation. Upgrade Stube before copying.')
            return json.load(response)
        finally:
            conn.close()

    def get(self, path):
        return self.request('GET', 'v1/' + path)

    def home(self):
        homes = [s['root'] for s in self.request('GET', 'files/v1/spaces')['items']
                 if s['kind'] == 'home']
        if len(homes) != 1:
            raise Stop('Stube Home unavailable. Check your account.')
        return homes[0]

    def private(self, node):
        local = node.rsplit(':', 1)[-1]
        item = self.request('GET', f'files/v1/nodes/{local}?private_home_only=true', private=True)
        if item['id'] != node:
            raise Stop('Destination identity changed. Check Files.')
        return item

    def listed(self, parent, node):
        local = parent.rsplit(':', 1)[-1]
        path = f'files/v1/folders/{local}/children'
        url = path
        while True:
            page = self.request('GET', url)
            for item in page['items']:
                if item['id'] == node:
                    return item
            if not (cursor := page.get('next_cursor')):
                raise Stop('Copy missing from listing. Check Files.')
            url = path + '?cursor=' + quote(cursor, safe='')

    def upload(self, source, row):
        digest = blake3()
        headers = {'Upload-Complete': '?1'}
        if row.size is not None:
            headers['Upload-Length'] = headers['Content-Length'] = str(row.size)
        with closing(source.read(row, digest)) as chunks:
            result = self.request('POST', 'v1/uploads', chunks, headers)
        if result['blake3'] != digest.hexdigest():
            raise Stop('Upload hash mismatch. Preview again.')
        source.verify(row, result['blake3'])
        return result['blake3']

    def create(self, row, parent, name, op, blob):
        data = {'parent': parent, 'name': name, 'private_home_only': True}
        if not row.folder:
            data.update(blob=blob, modified_at=row.date, on_conflict='fail')
        path = 'files/v1/' + ('folders' if row.folder else 'files')
        reply = self.request('POST', path, json.dumps(data).encode(), {
            'Content-Type': 'application/json', 'Idempotency-Key': f'"{op}"'})
        node = reply.get('id') if isinstance(reply, dict) else None
        kind = 'folder' if row.folder else 'file'
        uuid = r'[0-9a-f]{8}-[0-9a-f]{4}-7[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}'
        if not isinstance(node, str) or not re.fullmatch(f'stube:files:{kind}:' + uuid, node):
            raise Stop('Invalid creation identity. Resume using the same client.')
        return node


def check(item, row, parent, name, blob):
    if (item['parent'] != parent or item['name'] != normalized(name)
            or item['kind'] != ('folder' if row.folder else 'file')
            or not row.folder and (item['blake3'] != blob or not item['available']
                or row.size is not None and item['size'] != row.size
                or row.date and datetime.fromisoformat(item['modified_at']) != datetime.fromisoformat(row.date))):
        raise Stop('Path, date or content mismatch. Keep both copies and preview again.')


def record_path(source, dest, account, household, name):
    parts = [source.host, source.user, source.root, dest.host, account, household, key(name)]
    return Path.home() / '.stube-trials' / blake3(json.dumps(parts).encode()).hexdigest()


@contextmanager
def checkpoint(path, rows, name, forget=False):
    path.parent.mkdir(mode=0o700, exist_ok=True)
    info = path.parent.lstat()
    if not stat.S_ISDIR(info.st_mode) or info.st_uid != os.getuid() or info.st_mode & 0o077:
        raise Stop('Use a private checkpoint directory owned by your account.')
    with os.fdopen(os.open(path.parent / '.lock', os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW, 0o600), 'r+') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        if forget:
            path.unlink(missing_ok=True)
            yield None
            return
        plan = blake3(json.dumps([name, [vars(r) for r in rows]]).encode()).hexdigest()
        state = {'plan': plan, 'items': {}}
        if path.exists():
            with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW)) as saved:
                state = json.load(saved)
            if state['plan'] != plan:
                raise Stop('Source listing changed. Preview into a new private destination.')

        def save():
            with NamedTemporaryFile(dir=path.parent, mode='w', delete=False) as temp:
                json.dump(state, temp)
                temp.flush()
                os.fsync(temp.fileno())
            os.replace(temp.name, path)
            directory = os.open(path.parent, os.O_DIRECTORY)
            try:
                os.fsync(directory)
            finally:
                os.close(directory)

        yield state, save


def transfer(source, dest, rows, name, record=None):
    state, save = record or ({'items': {}}, lambda: None)
    home = dest.home()
    if state.setdefault('home', home) != home:
        raise Stop('Home changed. Choose a new destination.')
    done = {}
    for index, row in enumerate(rows):
        if row.gap:
            print('Skipped', ascii(row.path), row.gap)
            continue
        try:
            dest.private(home)
            for depth in range(len(row.path)):
                ancestor = done[row.path[:depth]]
                check(dest.private(ancestor[0]), *ancestor[1:])
            parent = done[row.path[:-1]][0] if row.path else home
            leaf = row.path[-1] if row.path else name
            saved = state['items'].setdefault(str(index), {})
            if not row.folder:
                if 'blob' in saved:
                    source.verify(row, saved['blob'])
                else:
                    saved['blob'] = dest.upload(source, row)
            blob = saved.get('blob')
            if 'id' not in saved:
                if 'op' not in saved:
                    saved.update(op=uuid4().hex, started=time.time(), client=dest.client)
                    save()
                if saved['client'] != dest.client:
                    raise Stop('Uncertain creation belongs to a different client. Check Files first.')
                if not 0 <= time.time() - saved['started'] < 23 * 3600:
                    raise Stop('Creation uncertain. Check Files and choose a new destination.')
                saved['id'] = dest.create(row, parent, leaf, saved['op'], blob)
                save()
            node = saved['id']
            expected = (row, parent, leaf, blob)
            check(dest.private(node), *expected)
            check(dest.listed(parent, node), *expected)
            done[row.path] = (node, *expected)
            print('Verified', ascii(row.path or name))
        except (Stop, OSError, HTTPException, ValueError, KeyError, TypeError):
            print('Failed', ascii(row.path or name), 'Check access and retry with the same folder.')
            if () in done:
                print(f'https://{dest.host}/app/files/folder/{done[()][0]}')
            for pending in rows[index+1:]:
                print('Remaining', ascii(pending.path))
            raise
    partial = len(done) != len(rows) or any(
        not row.folder and (not row.date or row.size is None) for row in rows)
    print('Partial copy. Review gaps and unknown metadata.' if partial else 'Verified copy')
    print(f'https://{dest.host}/app/files/folder/{done[()][0]}')


def preview(rows, name, usage):
    print('Destination in private Home', ascii(name))
    for level in ('account', 'household'):
        info = usage[level]
        free = 'unknown'
        if info and info['limit_bytes'] is not None:
            free = max(0, info['limit_bytes'] - info['used_bytes'] - info['reserved_bytes'])
        print(level, 'available bytes', free)
    folders = sum(r.folder for r in rows)
    print(f'{folders} folders including root, {len(rows)-folders} files or gaps,',
          sum(r.size or 0 for r in rows), 'known bytes')
    for row in rows:
        print(ascii('/'.join(row.path) or '.'), row.gap or ('folder' if row.folder else
              f'{row.size if row.size is not None else "unknown"} bytes, {row.date or "unknown date"}'))
    print('Excludes shares, ownership, prior versions, trash and hidden or unreadable items.')
    print('Estimate only. Later changes and hidden entries cannot be certified.')


def run(source, server, token, name):
    if not supported(name):
        raise Stop('Choose a valid new folder name.')
    stube = Stube(server, token)
    session = stube.get('me/session')
    if not session['account_id'] or not session['household_id']:
        raise Stop('Sign in to a Stube household.')
    if not {'core:read', 'core:write', 'files:read', 'files:write'} <= set(session['scopes']):
        raise Stop('Stube access insufficient. Sign in with core:read, core:write, files:read and files:write.')
    stube.client = session.get('client_id')
    rows = source.scan()
    print('Nextcloud', ascii((source.host, source.user, source.root)))
    print('Stube', ascii((stube.host, session['account_id'], session['household_id'])))
    preview(rows, name, stube.get('storage/usage'))
    book = record_path(source, stube, session['account_id'], session['household_id'], name)
    choice = input('Type COPY to start or resume, FORGET to erase local progress, or Enter to cancel > ')
    if choice == 'FORGET':
        with checkpoint(book, rows, name, forget=True):
            print('Forgot local progress. Both libraries are unchanged.')
    elif choice == 'COPY':
        if source.scan() != rows:
            raise Stop('Nextcloud changed after preview. Preview again.')
        with checkpoint(book, rows, name) as state:
            transfer(source, stube, rows, name, state)
    else:
        print('Cancelled. Nothing copied.')


if __name__ == '__main__':
    warnings.simplefilter('error', GetPassWarning)
    try:
        source = Source(input('Nextcloud HTTPS WebDAV folder URL > '),
                        input('Nextcloud username > '), getpass('Nextcloud app password > '))
        run(source, input('Stube HTTPS origin > '), getpass('Stube access token > '),
            input('New folder name > '))
    except Stop as error:
        sys.exit(str(error))
    except (OSError, HTTPException, ValueError, ParseError, EOFError, KeyboardInterrupt,
            GetPassWarning, KeyError, TypeError):
        sys.exit('Stopped. Check the terminal, connection and server responses.')
