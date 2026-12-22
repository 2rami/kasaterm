"""Closing the last pane of a room: rooms opened on request go away, a person's room gets a fresh shell."""
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time
import urllib.request
import uuid

if sys.platform != 'darwin':
    raise SystemExit('This fixture runs the macOS app')
ROOT = Path(__file__).resolve().parents[5] if len(Path(__file__).resolve().parents) > 5 else Path.cwd()
BIN = Path(os.environ.get('CARGO_TARGET_DIR', ROOT / 'target')) / 'debug/kasaterm'
RUN = Path(tempfile.mkdtemp(prefix='kt-requested-', dir='/tmp'))
OPENER = urllib.request.build_opener(urllib.request.ProxyHandler({}))
print('artifacts:', RUN, flush=True)


def wait_for(what, predicate, timeout=30):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        value = predicate()
        if value:
            return value
        time.sleep(.1)
    raise TimeoutError(what)


class App:
    def __init__(self, restore):
        self.log = RUN / 'kasaterm-app.log'
        self.log.unlink(missing_ok=True)
        sock = RUN / 'app.sock'
        sock.unlink(missing_ok=True)
        (RUN / 'settings.json').write_text(json.dumps({'lid_away': False, 'shim_inject': False, 'onboarding_complete': True}))
        env = {k: v for k, v in os.environ.items() if k in {'HOME', 'USER', 'LOGNAME', 'PATH', 'LANG'}}
        env.update({'TMPDIR': f'{RUN}/', 'NO_PROXY': '127.0.0.1,localhost',
                    'KASATERM_SESSION_FILE': f'{RUN}/session.json', 'KASATERM_SETTINGS_FILE': f'{RUN}/settings.json',
                    'KASATERM_WINDOW_FILE': f'{RUN}/window.json', 'KASATERM_STUDENTS_DIR': f'{RUN}/students',
                    'KASATERM_PET_DIR': f'{RUN}/pet', 'KASATERM_DEVICE_FILE': f'{RUN}/device.json',
                    'KASATERM_COLLAB_ROOT': f'{RUN}/collab', 'KASATERM_KASANET_KEY': f'{RUN}/kasanet.key',
                    'KASATERM_KASANET': 'off', 'KASATERM_MACHINES': '[]', 'KASATERM_MACHINE_ID': uuid.uuid4().hex,
                    'KASATERM_SELF_LABEL': 'fixture', 'KASATERM_SOCKET_PATH': str(sock), 'KASATERM_SHELL': '/bin/sh',
                    'KASATERM_CWD': str(RUN), 'KASATERM_WINDOW_SIZE': '1000,700', 'KASATERM_WINDOW_POS': '40,100',
                    'KASATERM_NO_FOCUS': '1', 'KASATERM_NO_AUTOSUGGEST': '1', 'KASATERM_NOTIFICATION_PROBE': '1',
                    'KASATERM_AUTOQUIT_MS': '90000', 'KASATERM_AUTORESTORE': restore, 'KASATERM_SERVER_RESTORE_TEST': '1'})
        if restore == 'fresh':
            env.update({'KASATERM_AUTOWINDOWS': '1', 'KASATERM_AUTOWINDOWS_MS': '500'})
        self.out = (RUN / f'launcher-{restore}.log').open('wb')
        self.proc = subprocess.Popen([str(BIN)], cwd=RUN, env=env, stdout=self.out, stderr=subprocess.STDOUT)

        def port():
            assert self.proc.poll() is None, 'app exited'
            found = re.findall(r'HTTP on 127\.0\.0\.1:(\d+)', self.log.read_text(errors='replace')) if self.log.exists() else []
            return found[-1] if found and sock.exists() else None
        number = wait_for('port', port)
        assert number != '8765', 'fixture must not use the user app port'
        self.base = f'http://127.0.0.1:{number}'

    def post(self, path, payload):
        request = urllib.request.Request(self.base + path, data=json.dumps(payload).encode(), headers={'Content-Type': 'application/json'})
        with OPENER.open(request, timeout=15) as response:
            reply = json.load(response)
        assert reply.get('ok'), reply
        return reply

    def cmd(self, method, **params):
        return self.post('/cmd', {'method': method, 'params': params}).get('result')

    def rooms(self):
        with OPENER.open(self.base + '/term/panes', timeout=15) as response:
            rows = json.load(response)
        rooms = {}
        for row in rows:
            if not row.get('closed') and not row.get('detached'):
                rooms.setdefault(row['window'], set()).add(row['id'])
        return [rooms[k] for k in sorted(rooms)]

    def spawn(self, query):
        pane = self.post('/spawn-shell?' + query, {})['surface']
        wait_for('spawned pane', lambda: any(pane in room for room in self.rooms()))
        return pane

    def close(self, pane):
        self.cmd('surface.close', surface_id=pane)
        wait_for(f'{pane} closed', lambda: not any(pane in room for room in self.rooms()))
        time.sleep(.6)
        return self.rooms()

    def quit(self):
        if self.proc.poll() is None:
            self.proc.terminate()
            try:
                self.proc.wait(timeout=8)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                self.proc.wait()
        self.out.close()


failed = []


def check(name, ok, detail):
    print('PASS' if ok else 'FAIL', name, '' if ok else detail, flush=True)
    if not ok:
        failed.append(name)


app = App('fresh')
try:
    person = wait_for('two rooms made without a request', lambda: (lambda r: r if len(r) == 2 else None)(app.rooms()))
    pane = min(person[1])
    after = app.close(pane)
    check('person-room-stays', len(after) == 2 and len(after[1]) == 1 and pane not in after[1], after)

    base = app.rooms()
    pane = app.spawn('window=new&cwd=/tmp')
    after = app.close(pane)
    check('requested-front-room-goes', after == base, after)

    base = app.rooms()
    pane = app.spawn('window=new&cwd=/tmp')
    front = app.spawn('window=new&cwd=/tmp')
    after = app.close(pane)
    check('requested-back-room-goes', after == base + [{front}], after)
    app.close(front)

    base = app.rooms()
    first = app.spawn('window=new&cwd=/tmp')
    second = app.spawn(f'beside=%25{first[1:]}&cwd=/tmp')
    after = app.close(first)
    check('requested-room-stays-with-another-pane', after == base + [{second}], after)
    after = app.close(second)
    check('requested-room-goes-with-its-last-pane', after == base, after)

    base = app.rooms()
    first = app.spawn('window=new&cwd=/tmp')
    second = app.spawn(f'beside=%25{first[1:]}&cwd=/tmp')
    app.cmd('surface.launch', surface_id=first, command='exit')
    wait_for('shell exited', lambda: not any(first in room for room in app.rooms()))
    after = app.close(second)
    check('requested-room-goes-after-its-first-shell-exits', after == base, after)

    base = app.rooms()
    beside = app.spawn(f'beside=%25{min(base[1])[1:]}&cwd=/tmp')
    app.close(min(base[1]))
    after = app.close(beside)
    check('pane-requested-in-a-person-room-keeps-the-room', len(after) == len(base) and len(after[1]) == 1, after)

    pane = app.spawn('window=new&cwd=/tmp')
    want = len(app.rooms())
    wait_for('saved session', lambda: f'"{pane}"' in (RUN / 'session.json').read_text(errors='replace') if (RUN / 'session.json').exists() else False)
    time.sleep(1)
finally:
    app.quit()

app = App('restore')
try:
    rooms = wait_for('restored rooms', lambda: (lambda r: r if len(r) == want else None)(app.rooms()))
    after = app.close(min(rooms[-1]))
    check('requested-room-goes-after-restart', after == rooms[:-1], after)
finally:
    app.quit()
raise SystemExit(f'failed: {failed}' if failed else 0)
