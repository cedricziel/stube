"""Loopback rehearsal invoked by the private_import host test."""

import os
from http.client import HTTPConnection
from tempfile import TemporaryDirectory
from unittest.mock import Mock, patch

from test_copy import Reply
from test_preview import ROOT, listing
from trial import Source, run


def rehearse():
    addr = os.environ['TRIAL_ADDR']
    assert addr.startswith('127.0.0.1:') and addr[10:].isdigit()
    source = Source('https://old.test' + ROOT, 'member', 'synthetic')
    files = {'One': b'abc', 'Two': b'def'}
    original = files.copy()
    reads = []

    def connection(host, timeout):
        if host == addr:
            return HTTPConnection(host, timeout=timeout)
        assert host == 'old.test'
        conn = Mock()

        def request(method, path, body=None, headers=None):
            if method == 'PROPFIND':
                assert path in (ROOT, ROOT + 'Empty/')
                entries = [(path, 'folder')]
                if path == ROOT:
                    entries.extend([(ROOT + 'Empty/', 'folder'), (ROOT + 'One', 'file'),
                                    (ROOT + 'Two', 'file')])
                data = listing(*entries).replace(b'>12<', b'>3<').replace(
                    b'</getcontentlength>', b'</getcontentlength><getlastmodified>'
                    b'Thu, 02 Jan 2025 03:04:05 GMT</getlastmodified>')
                result = Reply(data, 207)
            else:
                assert method == 'GET'
                name = path.removeprefix(ROOT)
                result = Reply(files[name])
                if name == 'Two' and name not in reads:
                    result.read = Mock(side_effect=[b'd', OSError('synthetic interruption')])
                reads.append(name)
            conn.getresponse.return_value = result

        conn.request.side_effect = request
        return conn

    with TemporaryDirectory() as home, patch.dict(os.environ, HOME=home), \
            patch('builtins.input', return_value='COPY'), patch('trial.HTTPSConnection', connection):
        args = (source, 'https://' + addr, os.environ['TRIAL_TOKEN'], 'Holiday trial')
        try:
            run(*args)
        except OSError as error:
            assert str(error) == 'synthetic interruption'
        else:
            raise AssertionError('Expected interruption during Two')
        run(*args)
        assert files == original
        assert reads == ['One', 'One', 'Two', 'One', 'Two', 'Two']


if __name__ == '__main__':
    rehearse()
