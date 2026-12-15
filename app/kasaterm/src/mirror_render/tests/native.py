"""PC mirrors of Claude/Codex panes start in the fullscreen view and hold the source grid while viewed.

A source app runs a stand-in Codex (a process named `codex`) that logs every PTY size it is given and every byte it
receives. Its conversation record is bound, so the drawn view can open. Viewer apps mirror that pane and check:

- `default`: the mirror opens fullscreen and takes the source grid; choosing the drawn view releases it, choosing
  fullscreen again takes it back, and closing the viewer returns the source to its own layout.
- `pair`: two viewers of different sizes. The later one wins once and the two never take the grid back and forth.
- `same`: two viewers of the same size. When the winner closes, the source returns to its own layout instead of
  the yielded viewer's size (that lease used to stay and pin the grid while nobody looked).
- `wheel`: with the source in a mouse-reporting alternate screen, the viewer's wheel reaches the source app.
"""
import argparse
import json
import os
import pathlib
import re
import subprocess
import sys
import tempfile
import time
import urllib.request

if sys.platform != 'darwin':
    raise SystemExit('This fixture drives the macOS app')
CASES = ['default', 'pair', 'same', 'wheel']
parser = argparse.ArgumentParser()
parser.add_argument('--case', action='append', choices=CASES)
args = parser.parse_args()
repo = pathlib.Path(__file__).resolve().parents[5]
target = pathlib.Path(os.environ.get('CARGO_TARGET_DIR', str(repo / 'target'))) / 'debug'
binary = target / 'kasaterm'
root = pathlib.Path(tempfile.mkdtemp(prefix='kt-mirror-full-', dir='/tmp'))
print('artifacts:', root, flush=True)
opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
base_env = {k: v for k, v in os.environ.items() if not k.startswith(('KASATERM_', 'CMUX_', 'CLAUDE_', 'CODEX_'))}
base_env.pop('NO_COLOR', None)

sizes = root / 'sizes.log'
received = root / 'received.log'
alt_flag = root / 'alt'
tui = root / 'tui.py'
tui.write_text(f'''
import os, select, signal, sys, time, tty
sizes = open({str(sizes)!r}, "a", buffering=1)
log = open({str(received)!r}, "a", buffering=1)
fd = sys.stdin.fileno()
tty.setraw(fd)
w = sys.stdout.write
alt = False
def draw(*_):
    cols, rows = os.get_terminal_size(fd)
    sizes.write("%.3f %d %d\\n" % (time.time(), cols, rows))
    if alt:
        w("\\x1b[?1049h\\x1b[?1000h\\x1b[?1006h")
    w("\\x1b[2J\\x1b[H")
    w("Codex fullscreen fixture %dx%d\\r\\n" % (cols, rows))
    for i in range(rows - 3):
        w("line %d of the fixture screen\\r\\n" % i)
    w("\\x1b[%d;1H\\u203a type here" % rows)
    sys.stdout.flush()
signal.signal(signal.SIGWINCH, draw)
draw()
while True:
    if not alt and os.path.exists({str(alt_flag)!r}):
        alt = True
        draw()
    if select.select([fd], [], [], 0.25)[0]:
        data = os.read(fd, 4096)
        if not data:
            break
        log.write("%.3f %r\\n" % (time.time(), data))
''')
bin_dir = root / 'bin'
bin_dir.mkdir()
launcher = root / 'codex.c'
# Harness detection reads the shell's direct child by process name.
launcher.write_text(f'#include <stdlib.h>\nint main(void){{return system("exec python3 -I {tui}");}}\n')
subprocess.run(['cc', str(launcher), '-o', str(bin_dir / 'codex')], check=True, capture_output=True)
shell = root / 'shell'
shell.write_text(f'#!/bin/sh\n{bin_dir / "codex"}\nexec sleep 600\n')
shell.chmod(0o700)
record = root / 'rollout.jsonl'
record.write_text(''.join(json.dumps({'type': 'event_msg', 'payload': {'type': kind, 'message': text}},
                                     ensure_ascii=False) + '\n'
                          for kind, text in [('user_message', '거울 시험'), ('agent_message', '풀스크린 기본 확인')]))


def wait_for(predicate, timeout=30, what='fixture condition'):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        value = predicate()
        if value:
            return value
        time.sleep(.25)
    raise TimeoutError(what)


class App:
    def __init__(self, name, extra):
        self.folder = root / name
        self.folder.mkdir()
        self.sock = self.folder / 'app.sock'
        assert len(str(self.sock).encode()) < 104
        env = {**base_env, 'TMPDIR': str(self.folder) + '/', 'NO_PROXY': '127.0.0.1,localhost',
               'KASATERM_SESSION_FILE': str(self.folder / 'session.json'),
               'KASATERM_SETTINGS_FILE': str(self.folder / 'settings.json'),
               'KASATERM_WINDOW_FILE': str(self.folder / 'window.json'),
               'KASATERM_STUDENTS_DIR': str(self.folder / 'students'), 'KASATERM_PET_DIR': str(self.folder / 'pet'),
               'KASATERM_DEVICE_FILE': str(self.folder / 'device.json'),
               'KASATERM_COLLAB_ROOT': str(self.folder / 'collab'),
               'KASATERM_KASANET_KEY': str(self.folder / 'kasanet.key'), 'KASATERM_KASANET': 'off',
               'KASATERM_AUTORESTORE': 'fresh', 'KASATERM_SOCKET_PATH': str(self.sock),
               'KASATERM_TEST_COPY_PATH': str(self.folder / 'clipboard.txt'), 'KASATERM_NO_FOCUS': '1', **extra}
        self.log = (self.folder / 'launcher.log').open('w')
        self.proc = subprocess.Popen([str(binary)], cwd=self.folder, env=env, stdout=self.log, stderr=subprocess.STDOUT)
        (self.folder / 'pid').write_text(str(self.proc.pid))
        self.base = None

    def app_log(self):
        log = self.folder / 'kasaterm-app.log'
        return log.read_text(errors='replace') if log.exists() else ''

    def ready(self):
        def port():
            if self.proc.poll() is not None:
                raise RuntimeError(f'app exited: {self.folder}')
            found = re.findall(r'HTTP on 127\.0\.0\.1:(\d+)', self.app_log())
            return found[-1] if found and self.sock.exists() else None
        number = wait_for(port, 60, 'app port')
        assert number != '8765', 'fixture must not use the user app port'
        self.base = 'http://127.0.0.1:' + number
        return self

    def get(self, path):
        with opener.open(self.base + path, timeout=15) as response:
            return json.loads(response.read())

    def stop(self):
        if self.proc.poll() is None:
            self.proc.terminate()
            try:
                self.proc.wait(10)
            except subprocess.TimeoutExpired:
                self.proc.kill()


def size_log():
    rows = sizes.read_text().split('\n') if sizes.exists() else []
    return [(float(t), (int(c), int(r))) for t, c, r in (row.split() for row in rows if row.strip())]


def size_at(moment):
    before = [size for t, size in size_log() if t <= moment]
    return before[-1] if before else None


def changes_between(start, end):
    """Distinct sizes the source took in (start, end], in order."""
    out = []
    for t, size in size_log():
        if start < t <= end and (not out or out[-1] != size):
            out.append(size)
    return out


def settle(seconds):
    """Waits until the source size has not changed for `seconds`; returns the size."""
    def quiet():
        log = size_log()
        return log and time.time() - log[-1][0] >= seconds and log[-1][1]
    return wait_for(quiet, seconds + 30, 'source size settles')


source = App('source', {'KASATERM_MACHINES': '[]', 'KASATERM_AUTOQUIT_MS': '900000', 'KASATERM_SHELL': str(shell),
                        'KASATERM_WINDOW_SIZE': '900,600'}).ready()
failures = []
viewers = []
try:
    wait_for(lambda: any(p.get('id') == '%0' and p.get('harness') == 'codex' for p in source.get('/term/panes')), 30,
             'stand-in codex seated')
    env = {**base_env, 'KASATERM_SOCKET_PATH': str(source.sock), 'KASATERM_PANE_ID': '%0'}
    subprocess.run([str(target / 'kasaterm-cli'), 'bind-transcript', str(record)], env=env, check=True,
                   capture_output=True)
    machine = source.get('/collab/where')
    machine_id = re.search(r'"machine_id":"(verify-[^"]+)"', json.dumps(machine, separators=(',', ':'))).group(1)
    mirror = {'KASATERM_MACHINES': json.dumps([{'label': 'src', 'base': source.base, 'machine_id': machine_id}]),
              'KASATERM_TEST_BOARD_REMOTE': '1', 'KASATERM_TEST_MIRROR_LABEL': 'src', 'KASATERM_TEST_MIRROR_PANE': '%0'}

    def viewer(name, size, extra=None):
        app = App(name, {**mirror, 'KASATERM_WINDOW_SIZE': size, 'KASATERM_AUTOQUIT_MS': '120000', **(extra or {})}).ready()
        viewers.append(app)
        wait_for(lambda: '[mirror-view-test] source=%0' in app.app_log(), 30, f'{name} mirror opened')
        return app

    def stop(app):
        app.stop()
        viewers.remove(app)

    own = settle(2)
    print('source own size', own, flush=True)
    for case in args.case or CASES:
        try:
            if case == 'default':
                start = time.time()
                app = viewer('default', '1500,950', {'KASATERM_AUTOCHAT': '12000:toggle;20000:toggle',
                                                     'KASATERM_AUTOCAPTURE_MS': '10000,17000',
                                                     'KASATERM_AUTOCAPTURE_PATH': str(root / 'default.png')})
                opened = time.time()
                held = wait_for(lambda: size_at(time.time()) != own and size_at(time.time()), 15, 'fullscreen mirror holds')
                if time.time() - opened > 6:
                    failures.append(f'default: took {time.time() - opened:.1f}s to hold the source')
                wait_for(lambda: '[autocapture]' in app.app_log() and (root / 'default-2.png').exists(), 40, 'captures')
                time.sleep(1)
                wait_for(lambda: size_at(time.time()) == held, 15, 'fullscreen again holds')
                seen = changes_between(start, time.time())
                if seen != [held, own, held]:
                    failures.append(f'default: fullscreen → drawn → fullscreen gave {seen}, expected {[held, own, held]}')
                stop(app)
                if settle(2) != own:
                    failures.append(f'default: closing the viewer left the source at {size_at(time.time())}')
            elif case in ('pair', 'same'):
                sizes_ab = ('1500,950', '1200,800') if case == 'pair' else ('1300,850', '1300,850')
                start = time.time()
                first = viewer(f'{case}-a', sizes_ab[0])
                a_size = wait_for(lambda: size_at(time.time()) != own and size_at(time.time()), 15, 'first viewer holds')
                settle(2)
                second = viewer(f'{case}-b', sizes_ab[1])
                if case == 'pair':
                    wait_for(lambda: size_at(time.time()) not in (own, a_size), 15, 'second viewer holds')
                else:
                    wait_for(lambda: '[mirror-view-test]' in second.app_log(), 15, 'second viewer opened')
                time.sleep(15)
                seen = changes_between(start, time.time())
                expected = 2 if case == 'pair' else 1
                if len(seen) != expected:
                    failures.append(f'{case}: source sizes while both viewed {seen} (expected {expected} changes)')
                stop(second)
                if settle(3) != own:
                    failures.append(f'{case}: after the winner closed the source stayed at {size_at(time.time())}, own {own}')
                stop(first)
                if settle(2) != own:
                    failures.append(f'{case}: source not back to {own}')
            elif case == 'wheel':
                alt_flag.write_text('1')
                wait_for(lambda: size_at(time.time()) is not None, 5)
                mark = time.time()
                app = viewer('wheel', '1500,950', {'KASATERM_AUTOWHEEL_MS': '9000', 'KASATERM_AUTOWHEEL': '4'})
                got = wait_for(lambda: [row for row in (received.read_text().splitlines() if received.exists() else [])
                                        if float(row.split(' ', 1)[0]) >= mark and '[<64;' in row], 30, 'wheel reaches source')
                print('wheel bytes', got[:2], flush=True)
                stop(app)
                alt_flag.unlink()
                settle(2)
        except TimeoutError as timeout:
            failures.append(f'{case}: timed out waiting for {timeout}')
            for app in list(viewers):
                stop(app)
            alt_flag.unlink(missing_ok=True)
        print(case, 'ok' if not any(f.startswith(case) for f in failures) else 'FAIL', flush=True)
finally:
    for app in list(viewers):
        app.stop()
    source.stop()
if failures:
    print('\n'.join(failures))
    sys.exit(1)
print('all ok')
