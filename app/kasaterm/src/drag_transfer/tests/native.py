"""Room moves between two isolated apps on loopback.

`room` drags a room card onto the other device's head and confirms the card. `separate` moves the two
conversations one at a time through the CLI. Either way both must arrive in one room named after the source
room and keep the names pinned on their panes. A whole-room move then closes the plain shell left in the source
room (and the room with it); single moves leave it alone.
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
import uuid

if sys.platform != 'darwin':
    raise SystemExit('This fixture drives the macOS app through AppKit events')
parser = argparse.ArgumentParser()
parser.add_argument('--case', action='append', choices=['room', 'separate'])
args = parser.parse_args()
repo = pathlib.Path(__file__).resolve().parents[5]
target = pathlib.Path(os.environ.get('CARGO_TARGET_DIR', str(repo / 'target'))) / 'debug'
binary, cli = target / 'kasaterm', target / 'kasaterm-cli'
root = pathlib.Path(tempfile.mkdtemp(prefix='kt-room-move-', dir='/tmp'))
print('artifacts:', root, flush=True)
opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
base_env = {k: v for k, v in os.environ.items() if not k.startswith(('KASATERM_', 'CMUX_', 'CLAUDE_', 'CODEX_'))}
base_env.pop('NO_COLOR', None)

bin_dir = root / 'bin'
bin_dir.mkdir()
(bin_dir / 'kasaterm-cli').symlink_to(cli)
harness = root / 'harness.c'
# A stand-in Claude: takes a seat like the identity hook, binds its conversation like the statusline,
# ends its turn like the stop hook, then waits at an input box.
harness.write_text(r'''
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
int main(int argc, char **argv) {
    const char *sid = NULL;
    for (int i = 1; i + 1 < argc; i++)
        if (!strcmp(argv[i], "--resume") || !strcmp(argv[i], "--session-id")) sid = argv[i + 1];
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
# The arrival check needs a zsh that marks its prompt, so the wrapper keeps the zsh name.
rc = root / 'rc'
rc.mkdir()
(rc / '.zshrc').write_text("unset HISTFILE\nPROMPT=$'%{\\e]133;A\\a%}fixture> %{\\e]133;B\\a%}'\n"
                           "preexec() { printf '\\033]133;C\\007'; }\nprecmd() { printf '\\033]133;D;0\\007'; }\n")
shell_dir = root / 'shell'
shell_dir.mkdir()
shell = shell_dir / 'zsh'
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
                    'KASATERM_AUTOQUIT_MS': '420000', 'KASATERM_WINDOW_SIZE': '1400,860', 'KASATERM_WINDOW_POS': '40,80',
                    'KASATERM_AUTODECKTIP': '1', 'KASATERM_NO_FOCUS': '1', 'KASATERM_NO_AUTOSUGGEST': '1',
                    'KASATERM_TEST_COPY_PATH': str(folder / 'clipboard.txt'),
                    'KASATERM_SHELL': str(shell), 'KASATERM_TEST_SHELL_RC': str(rc), **(extra or {})}
        self.log = (folder / 'launcher.log').open('w')
        self.started = time.monotonic()
        self.proc = subprocess.Popen([str(binary)], cwd=folder, env=self.env, stdout=self.log, stderr=subprocess.STDOUT)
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

    def cli(self, *argv, timeout=60):
        env = {**self.env, 'KASATERM_SOCKET_PATH': str(self.sock)}
        return subprocess.run([str(cli), *argv], env=env, capture_output=True, text=True, timeout=timeout)

    def panes(self):
        return [r for r in self.http('/term/panes') if not r.get('closed') and not r.get('detached')]

    def snapshot(self):
        reply = self.http('/transfer/snapshot')
        assert reply.get('ok'), reply
        return reply['snapshot']

    def capture(self, name):
        path = self.folder / f'{name}.png'
        out = self.cli('capture', '--window', str(path))
        if out.returncode == 0:
            subprocess.run(['sips', '-s', 'format', 'jpeg', '-s', 'formatOptions', '60', '-Z', '1200', str(path),
                            '--out', str(self.folder / f'{name}.jpg')], capture_output=True)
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


def slug(path):
    return ''.join(c if c.isascii() and c.isalnum() else '-' for c in path)


def run(case):
    folder = root / case
    folder.mkdir()
    dest = App(folder / 'mini', 'fixture-mini').ready()
    clicks = {}
    if case == 'room':
        clicks = {'KASATERM_AUTOCLICKS': 'drag:room:0>device:fixture-mini;native:move:move',
                  'KASATERM_AUTOCLICKS_MS': '30000', 'KASATERM_AUTOCLICKS_GAP_MS': '4000'}
    source = App(folder / 'book', 'fixture-book', {
        'KASATERM_MACHINES': json.dumps([{'label': 'fixture-mini', 'base': dest.base,
                                          'roots': {str(root.resolve()): str(root.resolve())}}]),
        'KASATERM_TEST_BOARD_REMOTE': '1', **clicks})
    try:
        return run_apps(case, folder, source, dest)
    except BaseException:
        for app in (source, dest):
            try:
                app.capture('failure')
                (app.folder / 'failure-snapshot.json').write_text(json.dumps(app.snapshot(), ensure_ascii=False, indent=2))
                for row in app.panes():
                    out = app.cli('peek', row['id'])
                    (app.folder / f"peek-{row['id'][1:]}.txt").write_text(out.stdout + out.stderr)
            except Exception as error:
                (app.folder / 'failure-dump-error.txt').write_text(repr(error))
        raise
    finally:
        source.close()
        dest.close()


def run_apps(case, folder, source, dest):
    source.ready()
    first = source.panes()[0]['id']
    second = source.rpc('surface.split', {'from': first, 'direction': 'right'})['surface']['id']
    shell_only = source.rpc('surface.split', {'from': second, 'direction': 'down'})['surface']['id']
    source.rpc('window.rename', {'surface_id': first, 'title': '작업방'})
    # The last room is never closed, so give the source another one to keep.
    source.rpc('window.new')
    names = {first: '설계 정리', second: '시험 돌리기'}
    sids = {}
    cwd = str(folder)
    for pane, name in names.items():
        sid = str(uuid.uuid4())
        sids[pane] = sid
        transcript = source.home / '.claude/projects' / slug(cwd) / f'{sid}.jsonl'
        transcript.parent.mkdir(parents=True, exist_ok=True)
        transcript.write_text(json.dumps({'type': 'user', 'sessionId': sid, 'cwd': cwd,
                                          'message': {'role': 'user', 'content': name}}, ensure_ascii=False) + '\n')
        source.rpc('surface.send_text', {'surface_id': pane, 'text': f"cd '{cwd}' && claude --session-id {sid}\r"})
        source.rpc('surface.rename', {'surface_id': pane, 'title': name})
    rows = lambda: {row['identity']['pane_id']: row for row in source.snapshot()['sessions']}
    wait_for(lambda: all(rows().get(p, {}).get('harness') == 'claude' and rows()[p]['identity'].get('session_id') == sids[p]
                         for p in names), 40, 'source conversations bound')
    wait_for(lambda: any(m.get('label') == 'fixture-mini' and m.get('online') for m in source.http('/machines').get('machines', [])),
             40, 'destination online')
    before = source.snapshot()
    (folder / 'source-before.json').write_text(json.dumps(before, ensure_ascii=False, indent=2))
    if case == 'room':
        log_mark = lambda text: text in source.app_log()
        wait_for(lambda: log_mark('[autoclicks] 0: drag'), 60, 'room card drag')
        time.sleep(1.5)
        source.capture('confirm')
        wait_for(lambda: log_mark('[autoclicks] 1: native'), 30, 'move confirmed')
    else:
        for pane in names:
            out = source.cli('machines', 'move', pane, 'fixture-mini', '--no-resume')
            (folder / f'move-{pane[1:]}.txt').write_text(out.stdout + out.stderr)
            assert out.returncode == 0, out.stdout + out.stderr
            wait_for(lambda: any(r['identity'].get('session_id') == sids[pane] for r in dest.snapshot()['sessions']),
                     90, f'{pane} arrived')

    progress = (folder / 'progress.jsonl').open('a')

    def arrived():
        snap = dest.snapshot()
        progress.write(json.dumps({'t': round(time.monotonic() - source.started, 1),
                                   'dest': [(r['identity']['pane_id'], r['identity'].get('session_id'), r.get('room_id'), r.get('harness'))
                                            for r in snap['sessions']],
                                   'source': [(r['identity']['pane_id'], r['identity'].get('session_id'), r.get('harness'), r.get('status'))
                                              for r in source.snapshot()['sessions']]}) + '\n')
        progress.flush()
        rows = [r for r in snap['sessions'] if r['identity'].get('session_id') in sids.values()]
        return snap if len(rows) == 2 and all(r.get('room_id') for r in rows) else None
    final = wait_for(arrived, 90, 'both conversations at the destination')
    source_titles = lambda: [room['title'] for room in source.snapshot()['rooms']]
    if case == 'room':
        try:
            wait_for(lambda: shell_only not in {p['id'] for p in source.panes()} and '작업방' not in source_titles(),
                     20, 'source room cleared')
        except Exception:
            pass
    time.sleep(2)
    final = dest.snapshot()
    after = source.snapshot()
    dest_panes = dest.panes()
    for name, value in [('dest-after.json', final), ('source-after.json', after), ('dest-panes.json', dest_panes),
                        ('source-panes.json', source.panes())]:
        (folder / name).write_text(json.dumps(value, ensure_ascii=False, indent=2))
    dest.capture('destination')
    source.capture('source-after')
    moved = [r for r in final['sessions'] if r['identity'].get('session_id') in sids.values()]
    rooms = {r['room_id'] for r in moved}
    titles = {room['id']: room['title'] for room in final['rooms']}
    by_sid = {r['identity']['session_id']: r for r in moved}
    checks = {
        'one_destination_room': len(rooms) == 1,
        'room_name_kept': [titles.get(room) for room in rooms] == ['작업방'],
        'session_names_kept': all(by_sid[sids[p]]['title'] == names[p] for p in names),
        'destination_has_only_the_conversations': sum(r.get('room_id') in rooms for r in final['sessions']) == len(moved),
        'conversations_left_source': not any(r['identity'].get('session_id') in sids.values() and r.get('harness')
                                             for r in after['sessions']),
    }
    left = shell_only in {r['identity']['pane_id'] for r in after['sessions']}
    if case == 'room':
        checks['confirmation_card'] = (source.folder / 'confirm.png').exists()
        checks['empty_shell_closed'] = not left
        checks['source_room_closed'] = '작업방' not in [room['title'] for room in after['rooms']]
    else:
        checks['shell_left_behind'] = left
    report = {'case': case, 'checks': checks}
    (folder / 'report.json').write_text(json.dumps(report, ensure_ascii=False, indent=2))
    print(json.dumps(report, ensure_ascii=False), flush=True)
    assert all(checks.values()), report
    return report


reports = [run(case) for case in (args.case or ['room', 'separate'])]
(root / 'success.json').write_text(json.dumps(reports, ensure_ascii=False, indent=2))
print('ALL ROOM MOVE CASES PASSED', root, flush=True)
