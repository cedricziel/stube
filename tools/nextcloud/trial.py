# /// script
# requires-python = ">=3.11"
# dependencies = ["defusedxml==0.7.1"]
# ///
"""Preview one Nextcloud WebDAV folder from the member's computer."""

import base64
import json
import re
import sys
import unicodedata
import warnings
from collections import Counter, deque
from dataclasses import dataclass
from email.utils import parsedate_to_datetime
from getpass import GetPassWarning, getpass
from http.client import HTTPSConnection, HTTPException
from urllib.parse import quote, unquote, urlsplit
from xml.etree.ElementTree import ParseError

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
    for stat in response.findall('{DAV:}propstat'):
        if stat.findtext('{DAV:}status', '').split()[1:2] == ['200']:
            for prop in stat.find('{DAV:}prop'):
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
            if doc.tag != '{DAV:}multistatus':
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


class Stube:
    def __init__(self, url, token):
        self.host, path = location(url)
        if path:
            raise Stop('Enter the Stube server origin only.')
        self.auth = 'Bearer ' + token

    def get(self, path):
        conn = HTTPSConnection(self.host, timeout=30)
        try:
            conn.request('GET', '/api/v1/' + path, headers={'Authorization': self.auth})
            response = conn.getresponse()
            if response.status != 200:
                raise Stop(f'Stube {response.status}. Check scopes and sign in again.')
            return json.load(response)
        finally:
            conn.close()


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
    rows = source.scan()
    print('Nextcloud', ascii((source.host, source.user, source.root)))
    print('Stube', ascii((stube.host, session['account_id'], session['household_id'])))
    preview(rows, name, stube.get('storage/usage'))
    print('Preview only. Nothing copied.')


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
