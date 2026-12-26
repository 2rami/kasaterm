"""PC mirrors of Claude/Codex panes start in the fullscreen view and hold the source grid while viewed.

A source app runs a stand-in Codex (a process named `codex`) that logs every PTY size it is given and every byte it
receives. Its conversation record is bound, so the drawn view can open. Viewer apps mirror that pane and check:

- `default`: the mirror opens fullscreen and takes the source grid; choosing the drawn view releases it, choosing
  fullscreen again takes it back, and closing the viewer returns the source to its own layout.
- `pair`: two viewers of different sizes. The later one wins once and the two never take the grid back and forth.
- `same`: two viewers of the same size. When the winner closes, the source returns to its own layout instead of
  the yielded viewer's size (that lease used to stay and pin the grid while nobody looked).
- `wheel`: with the source in a mouse-reporting alternate screen, the viewer's wheel reaches the source app.
- `reclaim`: two viewers trade the grid. The one that lost it shows the 「다른 기기 크기」 badge and takes it back on
  window focus, pointer movement over the pane, a badge click and wake. One person going back and forth between the two
  does not wait: the first movement after coming back fits within a second. Nothing flips while nobody touches. Steps wait for
  the viewers' reports (`KASATERM_TEST_MIRROR_RECLAIM_DIR`), not for a clock.
- `reclaim-shell`: the same against a plain zsh pane of a second source app (a shell mirror).
- `switch`: the viewer goes to another room and back. Nothing changes on the source or on screen; if another device took the
  size meanwhile, coming back shows the old picture and then the redrawn one, with no cut or blank picture between them.
- `behind`: the real mouse flicks onto two viewers and stops while another app is in front. Neither window is focused or clicked,
  and the one under the pointer still takes the grid. Moves the machine's pointer, so nobody should be using it.
"""
import argparse
import json
import os
import pathlib
import re
import socket
import subprocess
import sys
import tempfile
import time
import urllib.request

if sys.platform != 'darwin':
    raise SystemExit('This fixture drives the macOS app')
CASES = ['default', 'pair', 'same', 'wheel', 'reclaim', 'reclaim-shell', 'switch', 'behind']
parser = argparse.ArgumentParser()
parser.add_argument('--case', action='append', choices=CASES)
args = parser.parse_args()
# `behind` takes the pointer away from whoever is at the machine, so it only runs when named.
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
slow_flag = root / 'slow'
tui = root / 'tui.py'
tui.write_text(f'''
import os, select, signal, sys, time, tty
sizes = open({str(sizes)!r}, "a", buffering=1)
log = open({str(received)!r}, "a", buffering=1)
fd = sys.stdin.fileno()
tty.setraw(fd)
w = sys.stdout.write
alt = False
slow = {str(slow_flag)!r}
def draw(*_):
    cols, rows = os.get_terminal_size(fd)
    sizes.write("%.3f %d %d\\n" % (time.time(), cols, rows))
    if alt:
        w("\\x1b[?1049h\\x1b[?1000h\\x1b[?1006h")
    if os.path.exists(slow):
        time.sleep(0.06)
    w("\\x1b[2J\\x1b[H")
    if os.path.exists(slow):
        sys.stdout.flush()
        time.sleep(0.02)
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
        self.probe = pathlib.Path(env['KASATERM_TEST_MIRROR_RECLAIM_DIR']) if 'KASATERM_TEST_MIRROR_RECLAIM_DIR' in env else None
        if self.probe:
            self.probe.mkdir()
            (self.probe / 'cmds').write_text('')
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

    def rpc(self, method, params=None):
        with socket.socket(socket.AF_UNIX) as connection:
            connection.settimeout(25)
            connection.connect(str(self.sock))
            connection.sendall((json.dumps({'id': 'fixture', 'method': method, 'params': params or {}}) + '\n').encode())
            response = json.loads(connection.makefile('rb').readline())
        assert response.get('ok'), response
        return response.get('result')

    def capture(self, name):
        path = root / f'{name}.png'
        self.rpc('surface.capture', {'surface_id': '', 'path': str(path)})
        print('capture:', path, flush=True)

    def cmd(self, *lines):
        with (self.probe / 'cmds').open('a') as f:
            f.write(''.join(line + '\n' for line in lines))

    def reports(self):
        path = self.probe / 'report.jsonl'
        return [json.loads(line) for line in path.read_text().splitlines() if line.strip()] if path.exists() else []

    def mirror(self):
        """The viewer's latest report of its mirror pane: size, target, held, badge."""
        rows = [row['tabs'][0] for row in self.reports()[-3:] if row['tabs']]
        return rows[-1] if rows else None

    def stop(self):
        if self.proc.poll() is None:
            self.proc.terminate()
            try:
                self.proc.wait(10)
            except subprocess.TimeoutExpired:
                self.proc.kill()


def size_log():
    path = shell_sizes if watching_shell else sizes
    rows = path.read_text().split('\n') if path.exists() else []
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


def holds(app):
    s = app.mirror()
    return s if s and s['held'] and s['held'] == s['target'] and s['size'] == s['target'] else None


def shows_badge(app):
    s = app.mirror()
    return s if s and s['held'] is None and s['size'] != s['target'] and s['badge'] == 'Elsewhere' else None


def source_is(size):
    return size_at(time.time()) == tuple(size)


def reclaim_flow(case, viewer):
    """Two viewers trade one source grid; every step is a person's signal on one of them."""
    flips = []
    a = viewer(f'{case}-a', '1500,950', {'KASATERM_TEST_MIRROR_RECLAIM_DIR': str(root / f'{case}-a-probe')})
    a_size = tuple(wait_for(lambda: holds(a), 20, 'A holds when it starts viewing')['target'])
    wait_for(lambda: source_is(a_size), 15, 'source follows A')
    a.cmd('focus')
    b = viewer(f'{case}-b', '900,620', {'KASATERM_TEST_MIRROR_RECLAIM_DIR': str(root / f'{case}-b-probe')})
    b.cmd('focus')
    b_size = tuple(wait_for(lambda: holds(b), 20, 'B holds when it starts viewing')['target'])
    if b_size == a_size:
        return [f'{case}: viewers asked for the same size {a_size}']
    wait_for(lambda: source_is(b_size), 15, 'source follows B')
    wait_for(lambda: shows_badge(a), 15, 'A shows the other-device badge')
    a.capture(f'{case}-1-a-lost')
    start = time.time()

    def step(what, app, size, needle, *commands):
        """Commands go in order; a number between them is a pause (a pointer must stay a moment to count)."""
        mark = len(app.app_log())
        for command in commands:
            if isinstance(command, float):
                time.sleep(command)
            else:
                app.cmd(command)
        wait_for(lambda: holds(app), 15, what)
        wait_for(lambda: source_is(size), 15, f'source follows ({what})')
        if needle not in app.app_log()[mark:]:
            flips.append(f'{case}: {what} without {needle!r} in the log')
        return time.monotonic()

    step('focus reclaims', a, a_size, '[mirror-reclaim] focus:', 'blur', 'focus')
    wait_for(lambda: shows_badge(b), 15, 'B shows the badge')
    a.capture(f'{case}-2-a-focus')
    b.capture(f'{case}-2-b-lost')
    time.sleep(1.8)
    step('pointer reclaims', b, b_size, '[mirror-reclaim] pointer:', 'hover 0.32 0.42', .3, 'hover 0.62 0.52')
    wait_for(lambda: shows_badge(a), 15, 'A shows the badge again')
    quiet = len(size_log())
    time.sleep(6)
    if len(size_log()) != quiet:
        flips.append(f'{case}: the grid moved while nobody touched')

    # One person going back and forth: A takes it, B takes it a second later, and A fits as soon as its pointer moves again.
    step('A pointer reclaims', a, a_size, '[mirror-reclaim] pointer:', 'hover 0.30 0.40', .3, 'hover 0.60 0.55')
    time.sleep(1.0)
    step('B pointer takes it back', b, b_size, '[mirror-reclaim] pointer:', 'hover 0.40 0.45', .3, 'hover 0.66 0.58')
    wait_for(lambda: shows_badge(a), 15, 'A badge while the other device is used')
    time.sleep(.6)
    came_back = time.time()
    step('A pointer works again at once', a, a_size, '[mirror-reclaim] pointer:', 'hover 0.35 0.50', .1, 'hover 0.55 0.50')
    took = next((at - came_back for at, size in size_log() if at >= came_back and tuple(size) == a_size), None)
    print(f'{case}: coming back fitted in {took:.2f}s' if took is not None else f'{case}: no size change after coming back', flush=True)
    if took is None or took > 1.0:
        flips.append(f'{case}: coming back to A took {took}s')
    a.capture(f'{case}-3-a-back')

    wait_for(lambda: shows_badge(b), 15, 'B badge')
    # The probe walks the pointer to the badge first, and arriving already takes the grid.
    step('badge click reclaims', b, b_size, '[mirror-reclaim]', 'click-badge')
    b.capture(f'{case}-4-b-badge-click')
    time.sleep(1)
    step('wake reclaims', a, a_size, '[mirror-reclaim] wake:', 'wake')
    quiet = len(size_log())
    time.sleep(5)
    if len(size_log()) != quiet:
        flips.append(f'{case}: the grid moved after the last touch')

    seen = changes_between(start - .5, time.time())
    want = [a_size, b_size] + [a_size, b_size] * 2 + [a_size]
    if seen != want:
        flips.append(f'{case}: source sizes {seen}, expected {want}')
    # The badge never blinks: a run shorter than a few reports between two others is a flash.
    for app in (a, b):
        runs = []
        for row in app.reports():
            badge = row['tabs'][0]['badge'] if row['tabs'] else None
            if runs and runs[-1][0] == badge:
                runs[-1][2] = row['ms']
            else:
                runs.append([badge, row['ms'], row['ms']])
        short = [run for run in runs[1:-1] if run[0] and run[2] - run[1] < 300]
        if short:
            flips.append(f'{case}: badge blinked on {app.folder.name}: {short}')
    (root / f'{case}-report.json').write_text(json.dumps({'a': a_size, 'b': b_size, 'sizes': seen}, indent=2))
    return flips


def switch_flow(case, viewer):
    """Rooms and devices are switched with a click, so the pane has to be right at once and change its picture once."""
    flips = []
    a = viewer(f'{case}-a', '1500,950', {'KASATERM_TEST_MIRROR_RECLAIM_DIR': str(root / f'{case}-a-probe')})
    a_size = tuple(wait_for(lambda: holds(a), 20, 'A holds when it starts viewing')['target'])
    wait_for(lambda: source_is(a_size), 15, 'source follows A')
    a.cmd('focus')
    home = pictures(a)[-1]['view']['room']
    a.rpc('window.new')
    wait_for(lambda: pictures(a)[-1]['view']['room'] != home, 10, 'A is in another room')
    away = pictures(a)[-1]['view']['room']
    slow_flag.write_text('1')

    def back(what):
        at = time.time()
        a.cmd(f'room {home}')
        time.sleep(2)
        rows = [row for row in pictures(a) if row['at'] >= at and row['view']['room'] == home and row['view']['pictures']]
        shown = [(round(row['at'] - at, 3), row['view']['pictures'][0]) for row in rows]
        print(f'{case}: {what}:', [(when, p['cols'], p['rows'], p['written']) for when, p in shown], flush=True)
        return at, shown

    time.sleep(1.5)
    before = len(size_log())
    at, shown = back('nobody else touched')
    if len(size_log()) != before:
        flips.append(f'{case}: the source was resized by a trip to another room')
    if len(shown) != 1 or (shown[0][1]['cols'], shown[0][1]['rows']) != a_size:
        flips.append(f'{case}: coming back changed the picture: {shown}')

    a.cmd(f'room {away}')
    b = viewer(f'{case}-b', '900,620', {'KASATERM_TEST_MIRROR_RECLAIM_DIR': str(root / f'{case}-b-probe')})
    b_size = tuple(wait_for(lambda: holds(b), 20, 'B holds when it starts viewing')['target'])
    wait_for(lambda: source_is(b_size), 15, 'source follows B')
    time.sleep(1.5)
    at, shown = back('another device took the size')
    asked = next((t - at for t, size in size_log() if t >= at and size == a_size), None)
    print(f'{case}: the source was asked after {asked}s', flush=True)
    if asked is None or asked > .25:
        flips.append(f'{case}: the source got the size after {asked}s')
    sizes_shown = [(p['cols'], p['rows']) for _, p in shown]
    if sizes_shown != [b_size, a_size]:
        flips.append(f'{case}: pictures while fitting {shown}, expected one at {b_size} and one at {a_size}')
    elif shown[-1][1]['written'] < 200 or shown[-1][0] > .8:
        flips.append(f'{case}: the fitted picture came late or empty: {shown[-1]}')
    slow_flag.unlink()
    return flips


def pictures(app):
    path = app.probe / 'pictures.jsonl'
    return [json.loads(line) for line in path.read_text().splitlines() if line.strip()] if path.exists() else [{'at': 0, 'view': {'room': 0, 'pictures': []}}]


def move_mouse(x, y):
    import ctypes
    class Point(ctypes.Structure):
        _fields_ = [('x', ctypes.c_double), ('y', ctypes.c_double)]
    cg = ctypes.CDLL('/System/Library/Frameworks/ApplicationServices.framework/ApplicationServices')
    cg.CGEventCreateMouseEvent.restype = ctypes.c_void_p
    cg.CGEventCreateMouseEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint32, Point, ctypes.c_uint32]
    cg.CGEventPost.argtypes = [ctypes.c_uint32, ctypes.c_void_p]
    cg.CGEventPost(0, cg.CGEventCreateMouseEvent(None, 5, Point(x, y), 0))


def behind_flow(case, viewer):
    """The real pointer goes back and forth over two windows in the back; no click, no focus."""
    # Points on the screen. The pointer stays in the bottom fifth, below whatever window the front app shows.
    places = {'a': (10, 40, 760, 880), 'b': (790, 40, 560, 880)}
    apps, sizes = {}, {}
    for name, (x, y, w, h) in places.items():
        apps[name] = viewer(f'{case}-{name}', f'{w},{h}', {
            'KASATERM_WINDOW_POS': f'{x * 2},{y * 2}', 'KASATERM_TEST_MIRROR_RECLAIM_DIR': str(root / f'{case}-{name}-probe')})
        sizes[name] = tuple(wait_for(lambda: holds(apps[name]), 20, f'{name} holds when it starts viewing')['target'])
    if sizes['a'] == sizes['b']:
        return [f'{case}: viewers asked for the same size {sizes}']
    # A window that never had the focus believes it does until it is told otherwise.
    for app in apps.values():
        app.cmd('blur')
    subprocess.run(['open', '-a', 'Finder'], check=True)
    wait_for(lambda: shows_badge(apps['a']), 15, 'a shows the badge')
    failures = []
    for turn in ('a', 'b', 'a', 'b'):
        app, (x, y, w, h) = apps[turn], places[turn]
        # A flick that stops at once: nothing moves after the first tenth of a second.
        for k in range(6):
            move_mouse(x + w * (.4 + .05 * k), y + h * (.82 + .01 * k))
            time.sleep(.012)
        started = time.monotonic()
        while time.monotonic() - started < 8 and not (holds(app) and source_is(sizes[turn])):
            time.sleep(.03)
        if not holds(app):
            failures.append(f'{case}: the pointer over {turn} did not take the grid')
            continue
        print(f'{case}: {turn} followed the pointer in {time.monotonic() - started:.2f}s', flush=True)
        if any(row['focused'] for row in app.reports()[-3:]):
            failures.append(f'{case}: {turn} was focused, so this did not test a window in the back')
        time.sleep(1.2)
    return failures


def settle(seconds):
    """Waits until the source size has not changed for `seconds`; returns the size."""
    def quiet():
        log = size_log()
        return log and time.time() - log[-1][0] >= seconds and log[-1][1]
    return wait_for(quiet, seconds + 30, 'source size settles')


watching_shell = False
shell_sizes = root / 'shell-sizes.log'
shell_rc = root / 'shell-rc'
shell_rc.mkdir()
(shell_rc / '.zshrc').write_text(
    "unset HISTFILE\nzmodload zsh/datetime\nPROMPT='fixture> '\n"
    "size_note() { local s=(${(s: :)$(stty size </dev/tty)}); print -r -- \"$EPOCHREALTIME $s[2] $s[1]\" >> " + str(shell_sizes) + " }\n"
    "TRAPWINCH() { size_note }\nsize_note\n")
zsh_shell = root / 'zsh'
zsh_shell.write_text(f'#!/bin/sh\nexport ZDOTDIR={shell_rc}\nexec /bin/zsh -d -i\n')
zsh_shell.chmod(0o700)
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
    for case in args.case or [case for case in CASES if case != 'behind']:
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
            elif case == 'reclaim':
                failures.extend(reclaim_flow(case, viewer))
                for app in list(viewers):
                    stop(app)
                settle(2)
            elif case == 'switch':
                failures.extend(switch_flow(case, viewer))
                for app in list(viewers):
                    stop(app)
                settle(2)
            elif case == 'behind':
                failures.extend(behind_flow(case, viewer))
                for app in list(viewers):
                    stop(app)
                settle(2)
            elif case == 'reclaim-shell':
                shell_source = App('shell-source', {'KASATERM_MACHINES': '[]', 'KASATERM_AUTOQUIT_MS': '300000',
                                                    'KASATERM_SHELL': str(zsh_shell), 'KASATERM_WINDOW_SIZE': '900,600'}).ready()
                viewers.append(shell_source)
                watching_shell = True
                settle(2)
                shell_mirror = {**mirror, 'KASATERM_MACHINES': json.dumps([{'label': 'shell-src', 'base': shell_source.base}]),
                                'KASATERM_TEST_MIRROR_LABEL': 'shell-src'}

                def shell_viewer(name, size, extra=None):
                    app = App(name, {**shell_mirror, 'KASATERM_WINDOW_SIZE': size, 'KASATERM_AUTOQUIT_MS': '120000',
                                     **(extra or {})}).ready()
                    viewers.append(app)
                    wait_for(lambda: '[mirror-view-test] source=%0' in app.app_log(), 30, f'{name} mirror opened')
                    return app
                failures.extend(reclaim_flow(case, shell_viewer))
                for app in list(viewers):
                    stop(app)
                watching_shell = False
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
