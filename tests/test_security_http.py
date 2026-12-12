"""SQLite HTTP authorization regression tests.

Run against a freshly built binary, for example:
    TAGEBOT_TEST_BINARY=/path/to/tagebot-server python3 -m unittest discover -s tests -p 'test_security_http.py' -v

The service uses a temporary database and a loopback-only listener. Bot tokens
are deliberately made undecryptable before any broadcast request, so a broken
preflight cannot contact Telegram. These tests never use a real Bot token.
"""

import json
import base64
import hashlib
import hmac
import os
from contextlib import closing
from pathlib import Path
import socket
import sqlite3
import subprocess
import struct
import tempfile
import time
import unittest
import urllib.error
import urllib.request


class SecurityHttpTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        binary = os.environ.get('TAGEBOT_TEST_BINARY') or os.environ.get('TELEOPS_TEST_BINARY')
        if not binary:
            raise RuntimeError('Set TAGEBOT_TEST_BINARY to a freshly built tagebot-server executable')
        binary_path = Path(binary).resolve(strict=True)
        cls.binary_path = binary_path
        cls.tempdir = tempfile.TemporaryDirectory(prefix='tagebot-security-test-')
        cls.addClassCleanup(cls.tempdir.cleanup)
        cls.db_path = Path(cls.tempdir.name) / 'test.sqlite'
        with socket.socket() as sock:
            sock.bind(('127.0.0.1', 0))
            port = sock.getsockname()[1]
        cls.base = f'http://127.0.0.1:{port}'
        cls.opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        env = os.environ.copy()
        env.update({
            'LISTEN_ADDR': f'127.0.0.1:{port}',
            'DATABASE_URL': 'sqlite://' + cls.db_path.as_posix(),
            'APP_SECRET': 'integration-test-only-key-32-bytes-long',
            'STATIC_DIR': str(Path(cls.tempdir.name) / 'no-static-files'),
            'PUBLIC_URL': '',
            'RUST_LOG': 'error',
        })
        cls.process = subprocess.Popen([str(binary_path)], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        cls.addClassCleanup(cls.stop_server)
        deadline = time.monotonic() + 30
        while True:
            if cls.process.poll() is not None:
                raise RuntimeError(f'test server exited with status {cls.process.returncode}')
            try:
                status, _ = cls.request('GET', '/api/health')
                if status == 200:
                    break
            except (urllib.error.URLError, TimeoutError):
                pass
            if time.monotonic() >= deadline:
                raise RuntimeError('test server did not become ready')
            time.sleep(0.1)

        admin = cls.expect_ok('POST', '/api/auth/setup', {'username': 'security-admin', 'password': 'test-password'})['token']
        cls.admin = admin
        for username in ('tenant-a', 'tenant-b'):
            cls.expect_ok('POST', '/api/users', {'username': username, 'password': 'test-password'}, admin)
        cls.a = cls.expect_ok('POST', '/api/auth/login', {'username': 'tenant-a', 'password': 'test-password'})['token']
        cls.b = cls.expect_ok('POST', '/api/auth/login', {'username': 'tenant-b', 'password': 'test-password'})['token']
        cls.bot_a = cls.create_bot(cls.a, 'a-main')
        cls.bot_a_other = cls.create_bot(cls.a, 'a-other')
        cls.bot_b = cls.create_bot(cls.b, 'b-main')
        cls.group_a, cls.group_a_other, cls.group_b = 'security-group-a', 'security-group-a-other', 'security-group-b'
        with closing(sqlite3.connect(cls.db_path, timeout=10)) as db, db:
            for group, bot, tg_id in ((cls.group_a, cls.bot_a, -100001), (cls.group_a_other, cls.bot_a_other, -100002), (cls.group_b, cls.bot_b, -100003)):
                db.execute('INSERT INTO groups (id, bot_id, tg_chat_id, title, created_at, updated_at) VALUES (?, ?, ?, ?, 1, 1)', (group, bot, tg_id, group))
            for lottery, bot, group, tg_id in (('lottery-a', cls.bot_a, cls.group_a, -100001), ('lottery-b', cls.bot_b, cls.group_b, -100003)):
                db.execute('INSERT INTO lotteries (id, bot_id, group_id, tg_chat_id, title, prize, created_at) VALUES (?, ?, ?, ?, ?, ?, 1)', (lottery, bot, group, tg_id, 'test', 'test'))
            db.execute("INSERT INTO lottery_prizes (id, lottery_id, name, created_at) VALUES ('prize-b', 'lottery-b', 'victim prize', 1)")
            # A preflight regression must fail locally before any network call.
            db.execute("UPDATE bots SET token_encrypted = 'intentionally-invalid-test-ciphertext'")

        cls.rule = cls.expect_ok('POST', f'/api/groups/{cls.group_b}/filters', {'name': 'victim', 'pattern': 'test'}, cls.b)['rule']['id']
        cls.reply = cls.expect_ok('POST', f'/api/groups/{cls.group_b}/auto-replies', {'keyword': 'hello', 'reply_text': 'world'}, cls.b)['rule']['id']
        cls.item = cls.expect_ok('POST', f'/api/groups/{cls.group_b}/mall/items', {'title': 'victim item', 'cost_points': 10}, cls.b)['item']['id']

        # Establish that an authorized single target cannot get past the
        # malformed ciphertext; if this changes, do not continue the suite.
        status, _ = cls.request('POST', '/api/broadcasts', {'bot_id': cls.bot_a, 'content': 'test', 'target_group_ids': [cls.group_a]}, cls.a)
        if status != 500 or cls.count('broadcast_tasks') != 0:
            raise RuntimeError('The test-only no-network broadcast guard did not fail safely')

    @classmethod
    def stop_server(cls):
        cls.process.terminate()
        try:
            cls.process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            cls.process.kill()
            cls.process.wait(timeout=5)

    @classmethod
    def request(cls, method, path, body=None, token=None):
        headers = {'Accept': 'application/json'}
        data = None
        if body is not None:
            headers['Content-Type'] = 'application/json'
            data = json.dumps(body).encode('utf-8')
        if token:
            headers['Authorization'] = 'Bearer ' + token
        req = urllib.request.Request(cls.base + path, data=data, headers=headers, method=method)
        try:
            response = cls.opener.open(req, timeout=5)
        except urllib.error.HTTPError as exc:
            response = exc
        with response:
            payload = response.read().decode('utf-8')
            return response.status, json.loads(payload) if payload else {}

    @classmethod
    def expect_ok(cls, method, path, body=None, token=None):
        status, payload = cls.request(method, path, body, token)
        if status != 200 or not payload.get('ok'):
            raise AssertionError(f'{method} {path}: {status} {payload}')
        return payload

    @classmethod
    def create_bot(cls, token, name):
        return cls.expect_ok('POST', '/api/bots', {'name': name, 'token': 'dummy-test-token', 'mode': 'webhook', 'skip_verify': True}, token)['bot']['id']

    @classmethod
    def count(cls, table, where='', params=()):
        # Table/where are literals in this test suite, never external input.
        with closing(sqlite3.connect(cls.db_path, timeout=10)) as db:
            return db.execute('SELECT COUNT(*) FROM ' + table + ' ' + where, params).fetchone()[0]

    def test_foreign_bot_group_query_does_not_disclose_groups(self):
        status, payload = self.request('GET', f'/api/groups?bot_id={self.bot_b}', token=self.a)
        self.assertTrue(status in (403, 404) or (status == 200 and not payload.get('groups')), (status, payload))

    def test_server_rejects_missing_or_empty_app_secret(self):
        for secret in (None, ''):
            env = os.environ.copy()
            env.pop('APP_SECRET', None)
            if secret is not None:
                env['APP_SECRET'] = secret
            proc = subprocess.run([str(self.binary_path)], env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=5)
            self.assertNotEqual(proc.returncode, 0)
            self.assertIn(b'APP_SECRET', proc.stderr)

    def test_points_transfer_retry_keeps_later_earnings(self):
        with closing(sqlite3.connect(self.db_path, timeout=10)) as db, db:
            db.execute('INSERT INTO group_members (id, group_id, tg_user_id, points, joined_at, updated_at) VALUES (?, ?, ?, ?, 1, 1)', ('transfer-old', self.group_a, 7001, 100))
            db.execute('INSERT INTO group_members (id, group_id, tg_user_id, points, joined_at, updated_at) VALUES (?, ?, ?, ?, 1, 1)', ('transfer-new', self.group_a, 7002, 5))
        url = f'/api/groups/{self.group_a}/members/inherit'
        body = {'old_tg_user_id': 7001, 'new_tg_user_id': 7002, 'fee_percent': 10, 'request_id': 'http-transfer-test-1'}
        result = self.expect_ok('POST', url, body, self.a)
        self.assertEqual((result['transferred'], result['new_balance']), (90, 95))
        # A replay after new earnings must not transfer those earnings again.
        with closing(sqlite3.connect(self.db_path, timeout=10)) as db, db:
            db.execute('UPDATE group_members SET points = 7 WHERE group_id = ? AND tg_user_id = ?', (self.group_a, 7001))
        self.assertEqual(self.expect_ok('POST', url, body, self.a)['new_balance'], 95)
        with closing(sqlite3.connect(self.db_path, timeout=10)) as db:
            self.assertEqual(db.execute('SELECT points FROM group_members WHERE group_id = ? AND tg_user_id = ?', (self.group_a, 7001)).fetchone()[0], 7)
            self.assertEqual(db.execute('SELECT COUNT(*) FROM points_ledger WHERE id LIKE ?', ('points-transfer:http-transfer-test-1:%',)).fetchone()[0], 2)
        conflict = dict(body, new_tg_user_id=7003)
        self.assertEqual(self.request('POST', url, conflict, self.a)[0], 409)

    def test_attacker_cannot_delete_other_groups_resources(self):
        for path, table, resource_id in (
            (f'/api/groups/{self.group_a}/filters/{self.rule}', 'filter_rules', self.rule),
            (f'/api/groups/{self.group_a}/auto-replies/{self.reply}', 'auto_reply_rules', self.reply),
            (f'/api/groups/{self.group_a}/mall/items/{self.item}', 'mall_items', self.item),
        ):
            with self.subTest(table=table):
                status, _ = self.request('DELETE', path, token=self.a)
                self.assertIn(status, (403, 404))
                self.assertEqual(self.count(table, 'WHERE id = ? AND group_id = ?', (resource_id, self.group_b)), 1)

    def test_attacker_cannot_import_keys_to_other_groups_item(self):
        path = f'/api/groups/{self.group_a}/mall/items/{self.item}/cdkeys'
        status, _ = self.request('POST', path, {'codes': ['test-only-key']}, self.a)
        self.assertIn(status, (403, 404))
        self.assertEqual(self.count('mall_cdkeys', 'WHERE item_id = ?', (self.item,)), 0)
        self.assertEqual(self.count('mall_items', 'WHERE id = ? AND group_id = ?', (self.item, self.group_b)), 1)

    def test_attacker_cannot_delete_another_lotterys_prize(self):
        status, _ = self.request('DELETE', '/api/lotteries/lottery-a/prizes/prize-b', token=self.a)
        self.assertIn(status, (403, 404))
        self.assertEqual(self.count('lottery_prizes', 'WHERE id = ? AND lottery_id = ?', ('prize-b', 'lottery-b')), 1)

    def test_invalid_broadcast_targets_are_rejected_before_any_delivery_or_task(self):
        for label, targets, expected in (
            ('foreign tenant', [self.group_a, self.group_b], 403),
            ('other own bot', [self.group_a, self.group_a_other], 403),
            ('missing group', [self.group_a, 'missing-group'], 404),
            ('duplicate group', [self.group_a, self.group_a], 400),
        ):
            with self.subTest(case=label):
                status, payload = self.request('POST', '/api/broadcasts', {'bot_id': self.bot_a, 'content': 'test', 'target_group_ids': targets}, self.a)
                self.assertEqual(status, expected, payload)
                self.assertEqual(self.count('broadcast_tasks'), 0)

    def test_wrong_password_cannot_initialize_two_factor_authentication(self):
        status, payload = self.request('POST', '/api/auth/2fa/setup', {'password': 'incorrect-password'}, self.a)
        self.assertEqual(status, 400, payload)
        self.assertNotIn('secret', payload)
        self.assertEqual(self.count('users', 'WHERE username = ? AND totp_secret IS NOT NULL', ('tenant-a',)), 0)

    def test_disabled_and_reenabled_account_cannot_reuse_old_session(self):
        user = self.expect_ok('POST', '/api/users', {'username': 'tenant-session-test', 'password': 'test-password'}, self.admin)['user']
        old_token = self.expect_ok('POST', '/api/auth/login', {'username': 'tenant-session-test', 'password': 'test-password'})['token']
        self.assertEqual(self.request('GET', '/api/auth/me', token=old_token)[0], 200)
        self.expect_ok('PUT', f"/api/users/{user['id']}", {'is_active': False}, self.admin)
        self.assertEqual(self.request('GET', '/api/auth/me', token=old_token)[0], 401)
        self.expect_ok('PUT', f"/api/users/{user['id']}", {'is_active': True}, self.admin)
        self.assertEqual(self.request('GET', '/api/auth/me', token=old_token)[0], 401)
        new_token = self.expect_ok('POST', '/api/auth/login', {'username': 'tenant-session-test', 'password': 'test-password'})['token']
        self.assertEqual(self.request('GET', '/api/auth/me', token=new_token)[0], 200)

    def test_two_factor_requires_reauthentication_and_preserves_existing_secret(self):
        self.expect_ok('POST', '/api/users', {'username': 'tenant-2fa-test', 'password': 'test-password'}, self.admin)
        token = self.expect_ok('POST', '/api/auth/login', {'username': 'tenant-2fa-test', 'password': 'test-password'})['token']
        setup = self.expect_ok('POST', '/api/auth/2fa/setup', {'password': 'test-password'}, token)
        key = base64.b32decode(setup['secret'] + '=' * (-len(setup['secret']) % 8))
        counter = int(time.time()) // 30
        digest = hmac.new(key, struct.pack('>Q', counter), hashlib.sha1).digest()
        offset = digest[-1] & 15
        code = f"{(struct.unpack('>I', digest[offset:offset + 4])[0] & 0x7fffffff) % 1000000:06d}"
        enabled = self.expect_ok('POST', '/api/auth/2fa/enable', {'code': code}, setup['token'])
        token = enabled['token']
        status, _ = self.request('POST', '/api/auth/2fa/setup', {'password': 'test-password'}, token)
        self.assertEqual(status, 409)
        with closing(sqlite3.connect(self.db_path, timeout=10)) as db:
            stored_secret = db.execute('SELECT totp_secret FROM users WHERE username = ?', ('tenant-2fa-test',)).fetchone()[0]
        self.assertEqual(stored_secret, setup['secret'])
        for password, invalid_code in [('wrong', code), ('test-password', 'not-a-code')]:
            status, _ = self.request('POST', '/api/auth/2fa/disable', {'password': password, 'code': invalid_code}, token)
            self.assertEqual(status, 400)
        disabled = self.expect_ok('POST', '/api/auth/2fa/disable', {'password': 'test-password', 'code': code}, token)
        self.assertEqual(self.request('GET', '/api/auth/me', token=token)[0], 401)
        self.assertEqual(self.request('GET', '/api/auth/me', token=disabled['token'])[0], 200)


if __name__ == '__main__':
    unittest.main()
