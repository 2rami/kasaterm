"""Modifier-clicked file links in a mirror open on the viewing machine.

A source app runs a stand-in Codex: a process named `codex` that turns on SGR mouse reporting, draws an OSC 8 file
link, a bare absolute path and two link names the way Codex 0.177 draws `[name](/path)` in its full-screen
transcript (link color only, no OSC 8), and logs every byte it receives. Its conversation record holds the two
links. A viewer app mirrors that pane and checks:

- `probe`: Cmd+click on each of the four opens the source file through `/term/file` (the probe records the download
  instead of opening it); plain text, the bullet and the header stay unarmed. The video is over the phone's 32MB
  default, so it only arrives through the viewer's streamed download with a raised `max`.
- `click`: a plain click on a name reaches the source as press and release only. A same-cell drag report in between
  made Codex read the click as a drag and drop it.
- `fresh`: a name that reaches the record only after the viewer's last read still opens on Cmd+click, and a
  Cmd+click on a colored name that is in no record never leaks to the source.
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
    raise SystemExit('This fixture drives the macOS app through AppKit events')
CASES = ['probe', 'click', 'fresh']
parser = argparse.ArgumentParser()
parser.add_argument('--case', action='append', choices=CASES)
args = parser.parse_args()
repo = pathlib.Path(__file__).resolve().parents[5]
target = pathlib.Path(os.environ.get('CARGO_TARGET_DIR', str(repo / 'target'))) / 'debug'
binary = target / 'kasaterm'
root = pathlib.Path(tempfile.mkdtemp(prefix='kt-mirror-links-', dir='/tmp'))
print('artifacts:', root, flush=True)
opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
base_env = {k: v for k, v in os.environ.items() if not k.startswith(('KASATERM_', 'CMUX_', 'CLAUDE_', 'CODEX_'))}
base_env.pop('NO_COLOR', None)

files = root / 'files'
files.mkdir()
for name, body in {'osc8.txt': 'osc8 file body\n', 'plain.txt': 'plain path body\n',
                   'old.md': 'older answer\n', 'second.md': 'second label body\n', 'new.txt': 'new result body\n'}.items():
    (files / name).write_text(body)
(files / 'Salgu-Live2D.mp4').write_bytes(b'FAKE-MP4' * (5 << 20))
received = root / 'received.log'
tui = root / 'tui.py'
tui.write_text(f'''
import os, select, signal, sys, time, tty
log = open({str(received)!r}, "a", buffering=1)
fd = sys.stdin.fileno()
tty.setraw(fd)
w = sys.stdout.write
NAME = "\\x1b[38;2;148;226;213m• \\x1b[0;{{}}38;2;137;180;250m{{}}\\x1b[0m\\r\\n"
def draw(*_):
    w("\\x1b[?1000h\\x1b[?1002h\\x1b[?1006h\\x1b[2J\\x1b[H")
    w("Codex link fixture\\r\\n")
    w("OSC8: \\x1b]8;;file://{files}/osc8.txt\\x1b\\\\오에스씨 링크\\x1b]8;;\\x1b\\\\ 끝\\r\\n")
    w("PATH: {files}/plain.txt\\r\\n\\r\\n")
    w("  " + NAME.format("4;", "실제 리깅 영상 14초"))
    w("  " + NAME.format("", "영상 정답지와 한 바퀴 비교"))
    w("  " + NAME.format("", "새 결과 파일"))
    w("  일반 글자 줄\\r\\n")
    sys.stdout.flush()
signal.signal(signal.SIGWINCH, draw)
draw()
while True:
    if select.select([fd], [], [], 1.0)[0]:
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


def line(kind, message):
    return json.dumps({'type': 'event_msg', 'payload': {'type': kind, 'message': message}},
                      ensure_ascii=False, separators=(',', ':')) + '\n'


def reset_record():
    record.write_text(line('user_message', '링크 줘')
                      + line('agent_message', f'먼저 옛 답.\n\n- [영상 정답지와 한 바퀴 비교](<{files}/old.md>)')
                      + line('user_message', '다시')
                      + line('agent_message', '새 캐릭터를 만들었어.\n\n'
                             f'- [실제 리깅 영상 14초](<{files}/Salgu-Live2D.mp4>)\n'
                             f'- [영상 정답지와 한 바퀴 비교](<{files}/second.md>)\n- [웹](https://example.com/x)'))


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
               'KASATERM_TEST_COPY_PATH': str(self.folder / 'clipboard.txt'), 'KASATERM_WINDOW_SIZE': '1100,750',
               'KASATERM_NO_FOCUS': '1', **extra}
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


def cli(app, *argv, pane=None):
    env = {**base_env, 'KASATERM_SOCKET_PATH': str(app.sock)}
    if pane:
        env['KASATERM_PANE_ID'] = pane
    return subprocess.run([str(target / 'kasaterm-cli'), *argv], env=env, check=True, capture_output=True, text=True)


def opened(viewer):
    log = viewer.folder / 'opened-links.jsonl'
    return [json.loads(row) for row in log.read_text().splitlines()] if log.exists() else []


def source_received_since(mark):
    rows = received.read_text().splitlines() if received.exists() else []
    return [row.split(' ', 1)[1] for row in rows if float(row.split(' ', 1)[0]) >= mark]


source = App('source', {'KASATERM_MACHINES': '[]', 'KASATERM_AUTOQUIT_MS': '600000', 'KASATERM_SHELL': str(shell)}).ready()
failures = []
try:
    wait_for(lambda: any(p.get('id') == '%0' and p.get('harness') == 'codex' for p in source.get('/term/panes')), 30,
             'stand-in codex seated')
    machine = source.get('/collab/where')
    machine_id = re.search(r'"machine_id":"(verify-[^"]+)"', json.dumps(machine, separators=(',', ':'))).group(1)
    reset_record()
    cli(source, 'bind-transcript', str(record), pane='%0')
    machines = json.dumps([{'label': 'src', 'base': source.base, 'machine_id': machine_id}])
    mirror = {'KASATERM_MACHINES': machines, 'KASATERM_TEST_BOARD_REMOTE': '1', 'KASATERM_TEST_MIRROR_LABEL': 'src',
              'KASATERM_TEST_MIRROR_PANE': '%0', 'KASATERM_LINK_PROBE': '1'}

    def run_viewer(case, extra, settle):
        viewer = App(case, {**mirror, 'KASATERM_AUTOQUIT_MS': str(settle * 1000 + 15000), **extra}).ready()
        wait_for(lambda: '[mirror-view-test] source=%0' in viewer.app_log(), 30, 'mirror opened')
        return viewer

    for case in args.case or CASES:
        reset_record()
        mark = time.time()
        if case == 'probe':
            points = [['text:오에스씨', f'file://{files}/osc8.txt'], ['text:plain.txt', f'{files}/plain.txt'],
                      ['text:리깅 영상', f'{files}/Salgu-Live2D.mp4'], ['text:정답지와', f'{files}/second.md']]
            viewer = run_viewer(case, {'KASATERM_LINK_POINTS': json.dumps(points, ensure_ascii=False),
                                       'KASATERM_LINK_MISS_POINTS': json.dumps([['text:일반 글자'], ['text:•'], ['text:fixture']],
                                                                               ensure_ascii=False)}, 20)
            result = wait_for(lambda: (viewer.folder / 'link-probe.json').exists()
                              and json.loads((viewer.folder / 'link-probe.json').read_text()), 60, 'link probe')
            wait_for(lambda: len(opened(viewer)) >= 4, 15, 'four downloads')
            got = {row['target']: row for row in opened(viewer)}
            for point in points:
                row = got.get(point[1], {})
                local = pathlib.Path(row.get('downloaded', '/nonexistent'))
                expected = (files / pathlib.Path(point[1]).name).read_bytes()
                if not local.exists() or local.read_bytes() != expected:
                    failures.append(f'probe: {point[1]} not downloaded from the source ({row})')
            if result['failures']:
                failures.append(f"probe: {[c for c in result['checks'] if not c[1]]}")
        elif case == 'click':
            viewer = run_viewer(case, {'KASATERM_AUTOCLICKS': 'native:리깅 영상', 'KASATERM_AUTOCLICKS_MS': '8000'}, 12)
            wait_for(lambda: re.search(r'\[<\d+;\d+;\d+m', ''.join(source_received_since(mark))), 30, 'click forwarded')
            reports = source_received_since(mark)
            sgr = re.findall(r'\[<(\d+);\d+;\d+[Mm]', ''.join(reports))
            if '32' in sgr:
                failures.append(f'click: a still click reached the source with a drag report {reports}')
        elif case == 'fresh':
            viewer = run_viewer(case, {'KASATERM_AUTOCLICKS': 'cmd:정답지와;cmd:새 결과;cmd:새 결과',
                                       'KASATERM_AUTOCLICKS_MS': '8000', 'KASATERM_AUTOCLICKS_GAP_MS': '5000'}, 22)
            wait_for(lambda: '[autoclicks] 1:' in viewer.app_log(), 30, 'second click')
            time.sleep(2)
            with record.open('a') as out:
                out.write(line('agent_message', f'추가 결과.\n\n- [새 결과 파일](<{files}/new.txt>)'))
            wait_for(lambda: any(row['target'].endswith('/new.txt') for row in opened(viewer)), 20, 'fresh link opened')
            targets = [pathlib.Path(row['target']).name for row in opened(viewer)]
            if targets != ['second.md', 'new.txt']:
                failures.append(f'fresh: opened {targets}')
            leaked = source_received_since(mark)
            if leaked:
                failures.append(f'fresh: modifier clicks leaked to the source {leaked}')
        viewer.stop()
        print(case, 'ok' if not any(f.startswith(case) for f in failures) else 'FAIL', flush=True)
finally:
    source.stop()
if failures:
    print('\n'.join(failures))
    sys.exit(1)
print('all ok')
