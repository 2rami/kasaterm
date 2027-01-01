"""실제 창에서 AppKit 키로 Tab 완성 목록과 흐린 글자를 쓴다 — 고르기·좁히기·닫기와 지금 폴더에서 쳤던 명령 앞세우기."""
import json,os,pathlib,subprocess,sys,tempfile
if sys.platform != 'darwin': raise SystemExit('This fixture uses the macOS AppKit input path')
root=pathlib.Path(tempfile.mkdtemp(prefix='kt-complete-ui-',dir='/tmp')).resolve()
print('artifacts:',root,flush=True)
binary=pathlib.Path(os.environ.get('CARGO_TARGET_DIR',str(pathlib.Path(__file__).resolve().parents[5]/'target')))/'debug/kasaterm'
(root/'settings.json').write_text('{}')
work=root/'work'; other=root/'other'
for d in (work/'src/render',work/'screens',other): d.mkdir(parents=True)
for f in ('src/main.rs','src/markdown.rs','scripts one.sh','한글 문서.md'): (work/f).write_text('')
git=lambda *a: subprocess.run(['git','-c','user.name=t','-c','user.email=t@example.com',*a],cwd=work,check=True,capture_output=True)
git('init','-qb','main'); git('commit','-qm','x','--allow-empty'); git('branch','feature/one'); git('branch','feature/two')
state=root/'state.bin'
def quote(s): return "'"+str(s).replace("'","'\\''")+"'"
fixture=root/'fixture.zsh'
fixture.write_text('''unset HISTFILE
bindkey -e
PROMPT='p> '
RPROMPT=''
precmd_functions=(_kasaterm_osc133)
_kt_dump() { printf '%s\\0' "$BUFFER" >> '''+quote(state)+''' }
zle -N _kt_dump
bindkey '^X^D' _kt_dump
cd '''+quote(work)+'''
printf '\\e[2J\\e[H'
''')
(root/'shell-runs.tsv').write_text(
    f'0\t1\t{work}\tgit checkout feature/one\n0\t1\t{work}\tcargo test -p here\n0\t2\t{other}\tcargo test -p elsewhere\n')
plan=[]; expected=[]; shots=[]; t=7000
def key(spec,wait=300):
    global t
    plan.append((t,spec)); t+=wait
def dump(label,want):
    key('ctrl+x',60); key('ctrl+d',350); expected.append((label,want))
def reset(): key('ctrl+u',250)
def shot(name):
    global t
    shots.append((t+400,name)); t+=1400
key('text:cargo t',900); shot('ghost-here')
key('right'); dump('the ghost comes from this folder','cargo test -p here'); reset()
key('text:git s',500); key('tab',1500); shot('menu-long'); key('esc',300); reset()
key('text:git ch',500); key('tab',1500); shot('menu-git')
key('down'); key('up'); key('enter',600); dump('Enter takes the highlighted word, most used first','git checkout '); reset()
key('text:git ch',500); key('tab',1500); key('text:erry-p',600); shot('menu-narrowed')
key('tab',600); dump('typing narrows and Tab takes it','git cherry-pick '); reset()
key('text:git ch',500); key('tab',1500); key('esc',300); dump('Esc closes and keeps the line','git ch'); reset()
key('text:git ch',500); key('tab',1500); key('text:eck x',600); dump('a space drops the list','git check x'); reset()
key('text:cat src/ma',500); key('tab',1200); shot('menu-files'); key('down'); key('tab',600); dump('files keep their folder','cat src/markdown.rs '); reset()
key('text:cat scr',500); key('tab',1200); key('down'); key('tab',600); dump('spaces are quoted','cat scripts\\ one.sh '); reset()
key('text:cat ㅎㅏㄴ',500); key('tab',1200); dump('a syllable being composed is completed too','cat 한글\\ 문서.md '); reset()
key('text:git switch feature/',500); key('tab',1500); key('down'); key('enter',600); dump('branches','git switch feature/two '); reset()
key('text:print -l $HOM',500); key('tab',900); dump('variables stay with zsh','print -l $HOME'); reset()
quit_ms=t+2500
base={k:v for k,v in os.environ.items() if not k.startswith(('KASATERM_','CMUX_','ZDOTDIR'))}
base.pop('NO_COLOR',None)
env={**base,'TMPDIR':str(root),'KASATERM_SESSION_FILE':str(root/'session.json'),'KASATERM_SETTINGS_FILE':str(root/'settings.json'),'KASATERM_WINDOW_FILE':str(root/'window.json'),'KASATERM_STUDENTS_DIR':str(root/'students'),'KASATERM_PET_DIR':str(root/'pet'),'KASATERM_DEVICE_FILE':str(root/'device.json'),'KASATERM_COLLAB_ROOT':str(root/'collab'),'KASATERM_KASANET_KEY':str(root/'kasanet.key'),'KASATERM_KASANET':'off','KASATERM_MACHINES':'[]','KASATERM_AUTORESTORE':'fresh','KASATERM_SOCKET_PATH':str(root/'app.sock'),'KASATERM_NOTIFICATION_PROBE':'1','KASATERM_AUTOQUIT_MS':str(quit_ms),'KASATERM_WINDOW_SIZE':'1000,700','KASATERM_WINDOW_POS':'40,100','KASATERM_NO_FOCUS':'1','KASATERM_AUTOSEND':'source '+quote(fixture),'KASATERM_AUTOSEND_MS':'1200','KASATERM_AUTOKEYS':';'.join(f'{at}:{spec}' for at,spec in plan),'KASATERM_TEST_COPY_PATH':str(root/'copy.txt'),'KASATERM_AUTOCAPTURE_MS':','.join(str(at) for at,_ in shots),'KASATERM_AUTOCAPTURE_PATH':str(root/'shot.png')}
with (root/'app.log').open('w') as log:
    proc=subprocess.Popen([str(binary)],cwd=root,env=env,stdout=log,stderr=subprocess.STDOUT)
    try: proc.wait(timeout=quit_ms/1000+25)
    except subprocess.TimeoutExpired:
        proc.terminate()
        try: proc.wait(timeout=5)
        except subprocess.TimeoutExpired: proc.kill(); proc.wait()
        raise
for i,(_,name) in enumerate(shots,1):
    made=root/f'shot-{i}.png'
    if made.exists(): made.rename(root/f'{name}.png')
got=state.read_bytes().decode().split('\0')[:-1] if state.exists() else []
failures=[{'case':label,'want':want,'got':have} for (label,want),have in zip(expected,got+[None]*len(expected)) if want!=have]
print(json.dumps({'cases':len(expected),'failures':failures},ensure_ascii=False,indent=2))
assert proc.returncode==0,proc.returncode
assert not failures
print('ALL SHELL COMPLETION CASES PASSED',root)
