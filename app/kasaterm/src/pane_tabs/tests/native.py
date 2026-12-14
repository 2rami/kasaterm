"""Tab drags in a mirror room land on the source machine.

A source app holds one room: pane A with tabs [A, T] and pane B to its right. A viewer app mirrors that room and
drags with real AppKit mouse events. Each case checks the source layout, not the viewer's preview:

- `lift`: tab T dropped on B's lower half stands as its own pane under B, keeping its conversation and name.
- `first`: the first tab A dropped on B's right half stands right of B; T keeps A's old place.
- `own`: tab T dropped on its own pane's left half stands left of A.
- `merge`: pane B dropped on A's middle becomes A's last tab.
- `merge-pane`: pane A with both its tabs dropped on B's middle; B ends with tabs [B, A, T].
- `reorder`: tab T dropped on the front of A's strip becomes A's first tab.
- `offline`: the source stops answering; the viewer says so instead of quietly snapping back.
"""
import argparse
import json
import os
import pathlib
import re
import signal
import socket
import subprocess
import sys
import tempfile
import time
import urllib.request
import uuid

if sys.platform != 'darwin':
    raise SystemExit('This fixture drives the macOS app through AppKit events')
CASES = ['lift', 'first', 'own', 'merge', 'merge-pane', 'reorder', 'offline']
parser = argparse.ArgumentParser()
parser.add_argument('--case', action='append', choices=CASES)
parser.add_argument('--frames', action='store_true', help='capture viewer frames around the drag for a GIF')
args = parser.parse_args()
repo = pathlib.Path(__file__).resolve().parents[5]
target = pathlib.Path(os.environ.get('CARGO_TARGET_DIR', str(repo / 'target'))) / 'debug'
binary, cli = target / 'kasaterm', target / 'kasaterm-cli'
root = pathlib.Path(tempfile.mkdtemp(prefix='kt-mirror-tabs-', dir='/tmp'))
print('artifacts:', root, flush=True)
opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
base_env = {k: v for k, v in os.environ.items() if not k.startswith(('KASATERM_', 'CMUX_', 'CLAUDE_', 'CODEX_'))}
base_env.pop('NO_COLOR', None)

bin_dir = root / 'bin'
bin_dir.mkdir()
(bin_dir / 'kasaterm-cli').symlink_to(cli)
harness = root / 'harness.c'
# A stand-in Claude: takes a seat like the identity hook, binds its conversation, then waits at an input box.
harness.write_text(r'''
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
int main(int argc, char **argv) {
    const char *sid = NULL;
    for (int i = 1; i + 1 < argc; i++)
        if (!strcmp(argv[i], "--session-id")) sid = argv[i + 1];
    if (!sid) return 2;
    char cwd[4096];
    if (!getcwd(cwd, sizeof cwd)) return 3;
    char command[8192];
    snprintf(command, sizeof command,
             "port=$(cat \"${KASATERM_SOCKET_PATH%%.sock}.mcp_port\") && "
             "curl -sf -X POST \"http://127.0.0.1:$port/agent-identity?surface=$KASATERM_PANE_ID&sid=%s&pid=%d\" >/dev/null && "
             "kasaterm-cli report-cwd \"$KASATERM_PANE_ID\" '%s' '%s' >/dev/null 2>&1 && "
             "kasaterm-cli turn end >/dev/null 2>&1", sid, (int)getpid(), cwd, sid);
    if (system(command) != 0) return 4;
    printf("\033[?2004h\033[2J\033[HClaude Code fixture %s\r\n\r\n────────────────────────────\r\n❯ \r\n────────────────────────────\033[4;3H", sid);
    fflush(stdout);
    for (;;) pause();
}
''')
subprocess.run(['cc', str(harness), '-o', str(bin_dir / 'claude')], check=True, capture_output=True)
rc = root / 'rc'
rc.mkdir()
(rc / '.zshrc').write_text("unset HISTFILE\nPROMPT=$'%{\\e]133;A\\a%}fixture> %{\\e]133;B\\a%}'\n"
                           "preexec() { printf '\\033]133;C\\007'; }\nprecmd() { printf '\\033]133;D;0\\007'; }\n")
shell = root / 'shell'
shell.write_text('#!/bin/sh\nexport ZDOTDIR="${KASATERM_TEST_SHELL_RC:?}"\nexec /bin/zsh -d -i\n')
shell.chmod(0o700)


def wait_for(predicate, timeout=30, what='fixture condition'):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        value = predicate()
        if value:
            return value
        time.sleep(.25)
    raise TimeoutError(what)


class App:
    def __init__(self, folder, label, extra=None):
        self.folder = folder
        folder.mkdir()
        self.home = folder / 'home'
        self.home.mkdir()
        self.sock = folder / 'app.sock'
        assert len(str(self.sock).encode()) < 104
        (folder / 'settings.json').write_text(json.dumps({'lid_away': False, 'sidebar_body': 'map', 'shim_inject': False}))
        self.env = {**base_env, 'HOME': str(self.home), 'TMPDIR': str(folder), 'NO_PROXY': '127.0.0.1,localhost',
                    'PATH': f"{bin_dir}:{base_env.get('PATH', '/usr/bin:/bin')}",
                    'KASATERM_SESSION_FILE': str(folder / 'session.json'), 'KASATERM_SETTINGS_FILE': str(folder / 'settings.json'),
                    'KASATERM_WINDOW_FILE': str(folder / 'window.json'), 'KASATERM_STUDENTS_DIR': str(folder / 'students'),
                    'KASATERM_PET_DIR': str(folder / 'pet'), 'KASATERM_DEVICE_FILE': str(folder / 'device.json'),
                    'KASATERM_COLLAB_ROOT': str(folder / 'collab'), 'KASATERM_KASANET_KEY': str(folder / 'kasanet.key'),
                    'KASATERM_KASANET': 'off', 'KASATERM_MACHINES': '[]', 'KASATERM_AUTORESTORE': 'fresh',
                    'KASATERM_MACHINE_ID': uuid.uuid4().hex, 'KASATERM_SELF_LABEL': label,
                    'KASATERM_SOCKET_PATH': str(self.sock), 'KASATERM_NOTIFICATION_PROBE': '1',
                    'KASATERM_AUTOQUIT_MS': '180000', 'KASATERM_WINDOW_SIZE': '1400,860', 'KASATERM_WINDOW_POS': '40,80',
                    'KASATERM_AUTODECKTIP': '1', 'KASATERM_NO_FOCUS': '1', 'KASATERM_NO_AUTOSUGGEST': '1',
                    'KASATERM_TEST_COPY_PATH': str(folder / 'clipboard.txt'),
                    'KASATERM_SHELL': str(shell), 'KASATERM_TEST_SHELL_RC': str(rc), **(extra or {})}
        self.log = (folder / 'launcher.log').open('w')
        self.started = time.monotonic()
        self.proc = subprocess.Popen([str(binary)], cwd=folder, env=self.env, stdout=self.log, stderr=subprocess.STDOUT)
        (folder / 'pid').write_text(str(self.proc.pid))
        self.base = None

    def app_log(self):
        log = self.folder / 'kasaterm-app.log'
        return log.read_text(errors='replace') if log.exists() else ''

    def ready(self):
        def port():
            if self.proc.poll() is not None:
                raise RuntimeError(f'app exited: {self.folder}')
            matches = re.findall(r'HTTP on 127\.0\.0\.1:(\d+)', self.app_log())
            return matches[-1] if matches and self.sock.exists() else None
        number = wait_for(port, 60, 'app port')
        assert number != '8765', 'fixture must not use the user app port'
        self.base = 'http://127.0.0.1:' + number
        wait_for(self.panes, 30, 'first pane')
        return self

    def http(self, path, payload=None):
        data = None if payload is None else json.dumps(payload).encode()
        request = urllib.request.Request(self.base + path, data=data, headers={'Content-Type': 'application/json'})
        with opener.open(request, timeout=15) as response:
            return json.load(response)

    def rpc(self, method, params=None):
        with socket.socket(socket.AF_UNIX) as connection:
            connection.settimeout(25)
            connection.connect(str(self.sock))
            connection.sendall((json.dumps({'id': 'fixture', 'method': method, 'params': params or {}}) + '\n').encode())
            response = json.loads(connection.makefile('rb').readline())
        assert response.get('ok'), response
        return response.get('result')

    def cli(self, *argv, timeout=30):
        env = {**self.env, 'KASATERM_SOCKET_PATH': str(self.sock)}
        return subprocess.run([str(cli), *argv], env=env, capture_output=True, text=True, timeout=timeout)

    def panes(self):
        return [r for r in self.http('/term/panes') if not r.get('closed') and not r.get('detached')]

    def snapshot(self):
        reply = self.http('/transfer/snapshot')
        assert reply.get('ok'), reply
        return reply['snapshot']

    def notices(self):
        path = self.folder / 'notifications.jsonl'
        return path.read_text(errors='replace') if path.exists() else ''

    def capture(self, name):
        path = self.folder / f'{name}.png'
        self.cli('capture', '--window', str(path))
        return path

    def close(self):
        if self.proc.poll() is None:
            self.proc.terminate()
            try:
                self.proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                self.proc.wait()
        self.log.close()


def layout(app):
    """Source panes by id: the cell it sits in (`rect` in percent) and which pane it is a tab of."""
    return {r['id']: {'rect': r.get('rect'), 'tab_of': r.get('tab_of'), 'window': r.get('window')} for r in app.panes()}


def own_cell(rows, pane):
    return pane in rows and not rows[pane]['tab_of']


def beside(rows, moved, anchor, side):
    """`moved` sits on `side` of `anchor` and they share the other axis."""
    (mx, my, mw, mh), (ax, ay, aw, ah) = rows[moved]['rect'], rows[anchor]['rect']
    overlap_x = min(mx + mw, ax + aw) - max(mx, ax) > 0
    overlap_y = min(my + mh, ay + ah) - max(my, ay) > 0
    return {'left': mx + mw <= ax + .5 and overlap_y, 'right': mx >= ax + aw - .5 and overlap_y,
            'up': my + mh <= ay + .5 and overlap_x, 'down': my >= ay + ah - .5 and overlap_x}[side]


DRAGS = {
    'lift': lambda a, t, b: f'drag:tab:{t}>edge:{b}:down',
    'first': lambda a, t, b: f'drag:tab:{a}>edge:{b}:right',
    'own': lambda a, t, b: f'drag:tab:{t}>edge:{a}:left',
    # A pane dragged whole leaves the others spread over the room, so the middle of the room is the target's middle.
    'merge': lambda a, t, b: f'drag:handle:{b}>middle',
    'merge-pane': lambda a, t, b: f'drag:header:{a}>middle',
    'reorder': lambda a, t, b: f'drag:tab:{t}>before:{a}',
    'offline': lambda a, t, b: f'drag:tab:{t}>edge:{b}:down',
}
CLICK_MS = 16000
# A debug build holds the main thread about a second per capture, so recording slows the drag down and keeps
# one frame per step instead of a frame rate.
GLIDE_MS = 4000 if args.frames else 1400


def run(case):
    folder = root / case
    folder.mkdir()
    source = App(folder / 'src', 'fixture-source').ready()
    viewer = None
    try:
        a = source.panes()[0]['id']
        b = source.rpc('surface.split', {'from': a, 'direction': 'right'})['surface']['id']
        t = source.rpc('surface.new_tab', {'outer': a, 'focus': False})['surface']['id']
        sid = str(uuid.uuid4())
        source.rpc('surface.send_text', {'surface_id': t, 'text': f"cd '{folder}' && claude --session-id {sid}\r"})
        source.rpc('surface.rename', {'surface_id': t, 'title': '꺼낼 탭'})
        rows = lambda: {r['identity']['pane_id']: r for r in source.snapshot()['sessions']}
        wait_for(lambda: rows().get(t, {}).get('identity', {}).get('session_id') == sid, 40, 'tab conversation bound')
        before = rows()[t]
        start = layout(source)
        (folder / 'source-before.json').write_text(json.dumps(start, indent=2))
        extra = {'KASATERM_MACHINES': json.dumps([{'label': 'fixture-source', 'base': source.base}]),
                 'KASATERM_TEST_MIRROR_LABEL': 'fixture-source', 'KASATERM_TEST_MIRROR_PANE': a,
                 'KASATERM_TEST_MIRROR_ROOM': '1',
                 'KASATERM_AUTOCLICKS': DRAGS[case](a, t, b), 'KASATERM_AUTOCLICKS_MS': str(CLICK_MS),
                 'KASATERM_AUTOCLICKS_DRAG_MS': str(GLIDE_MS)}
        if args.frames:
            times = [CLICK_MS - 1000, *range(CLICK_MS + 600, CLICK_MS + GLIDE_MS + 600, 1200), CLICK_MS + GLIDE_MS + 1500,
                     CLICK_MS + GLIDE_MS + 3000, CLICK_MS + GLIDE_MS + 5000]
            extra['KASATERM_AUTOCAPTURE_MS'] = ','.join(map(str, times))
            extra['KASATERM_AUTOCAPTURE_PATH'] = str(folder / 'frames' / 'f.png')
            (folder / 'frames').mkdir()
        viewer = App(folder / 'view', 'fixture-viewer', extra).ready()
        wait_for(lambda: '[mirror-view-test] source=' in viewer.app_log(), 30, 'mirror room opened')
        stopped = False
        end = time.monotonic() + 60
        while '[autoclicks] 0:' not in viewer.app_log():
            if time.monotonic() > end:
                raise TimeoutError('drag did not start')
            if case == 'offline' and not stopped and time.monotonic() - viewer.started > CLICK_MS / 1000 - 3:
                source.proc.send_signal(signal.SIGSTOP)
                stopped = True
            viewer.cli('peek', '--json', timeout=10)
            time.sleep(.25)
        if '못 찾음' in viewer.app_log():
            raise RuntimeError('drag spot not found: ' + viewer.app_log().split('[autoclicks] 0:')[-1][:200])
        settle = time.monotonic() + 14
        while time.monotonic() < settle:
            viewer.cli('peek', '--json', timeout=10)
            time.sleep(.25)
        if stopped:
            source.proc.send_signal(signal.SIGCONT)
            time.sleep(2)
        after = layout(source)
        (folder / 'source-after.json').write_text(json.dumps(after, indent=2))
        (folder / 'viewer-after.json').write_text(json.dumps(viewer.panes(), indent=2))
        source.capture('source-after')
        viewer.capture('viewer-after')
        moved = rows().get(t, {})
        checks = {'nothing_lost': set(after) == set(start)}
        if case == 'lift':
            checks.update(tab_is_a_pane=own_cell(after, t), under_b=own_cell(after, t) and beside(after, t, b, 'down'),
                          conversation_kept=moved.get('identity', {}).get('session_id') == sid,
                          name_kept=moved.get('name') == before.get('name') and moved.get('title') == '꺼낼 탭')
        elif case == 'first':
            checks.update(first_is_a_pane=own_cell(after, a), right_of_b=own_cell(after, a) and beside(after, a, b, 'right'),
                          rest_is_a_pane=own_cell(after, t), rest_kept_place=own_cell(after, t) and beside(after, t, b, 'left'),
                          conversation_kept=moved.get('identity', {}).get('session_id') == sid)
        elif case == 'own':
            checks.update(tab_is_a_pane=own_cell(after, t), left_of_a=own_cell(after, t) and beside(after, t, a, 'left'))
        elif case == 'merge':
            checks.update(b_is_a_tab=after.get(b, {}).get('tab_of') == a)
        elif case == 'merge-pane':
            checks.update(a_is_a_tab=after.get(a, {}).get('tab_of') == b, t_is_a_tab=after.get(t, {}).get('tab_of') == b)
        elif case == 'reorder':
            order = source.cli('where', '--json')
            (folder / 'source-where.json').write_text(order.stdout)
            checks.update(order_changed=tab_order(order.stdout, a) == [t, a])
        elif case == 'offline':
            checks.update(source_unchanged=after == start,
                          viewer_said_so='탭을 꺼내지 못했어요' in viewer.notices())
        (folder / 'viewer-notices.jsonl').write_text(viewer.notices())
        report = {'case': case, 'checks': checks,
                  'tab_before': {k: before.get(k) for k in ('name', 'title')}, 'tab_after': {k: moved.get(k) for k in ('name', 'title')}}
        (folder / 'report.json').write_text(json.dumps(report, ensure_ascii=False, indent=2))
        print(json.dumps(report, ensure_ascii=False), flush=True)
        return report
    finally:
        if viewer:
            viewer.close()
        if source.proc.poll() is None:
            source.proc.send_signal(signal.SIGCONT)
        source.close()


def tab_order(where_json, outer):
    """The source's tab order for the cell holding `outer` — `where --json` lists tabs in strip order."""
    try:
        rooms = json.loads(where_json)['result']['rooms']
    except (ValueError, KeyError):
        return None
    for cell in (cell for room in rooms for cell in room['cells']):
        surfaces = [tab['surface'] for tab in cell['tabs']]
        if outer in surfaces:
            return surfaces
    return None


reports = [run(case) for case in (args.case or CASES)]
(root / 'reports.json').write_text(json.dumps(reports, ensure_ascii=False, indent=2))
failed = [r['case'] for r in reports if not all(r['checks'].values())]
print('FAILED' if failed else 'ALL MIRROR TAB CASES PASSED', failed or '', root, flush=True)
sys.exit(1 if failed else 0)
