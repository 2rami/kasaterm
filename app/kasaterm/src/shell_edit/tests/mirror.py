"""앱 둘 — 원본 기기의 셸 칸을 다른 기기에서 거울로 열고, 거기서 Tab 완성 목록과 흐린 글자를 쓴다."""
import json,os,pathlib,re,subprocess,sys,tempfile,time,urllib.request,uuid
if sys.platform != 'darwin': raise SystemExit('This fixture uses the macOS AppKit input path')
root=pathlib.Path(tempfile.mkdtemp(prefix='kt-complete-mirror-',dir='/tmp')).resolve()
print('artifacts:',root,flush=True)
binary=pathlib.Path(os.environ.get('CARGO_TARGET_DIR',str(pathlib.Path(__file__).resolve().parents[5]/'target')))/'debug/kasaterm'
work=root/'work'; (work/'src').mkdir(parents=True)
for f in ('src/main.rs','src/markdown.rs','두 낱말.txt'): (work/f).write_text('')
subprocess.run(['git','init','-qb','main'],cwd=work,check=True)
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
base={k:v for k,v in os.environ.items() if not k.startswith(('KASATERM_','CMUX_','ZDOTDIR'))}
base.pop('NO_COLOR',None)
apps=[]
def launch(name,quit_ms,**extra):
    d=root/name; d.mkdir(); (d/'settings.json').write_text('{}')
    if name=='source': (d/'shell-runs.tsv').write_text(f'0\t1\t{work}\tcargo test -p source-only\n')
    p=lambda n:str(d/n)
    env={**base,'TMPDIR':str(d),'NO_PROXY':'127.0.0.1,localhost','KASATERM_SESSION_FILE':p('session.json'),'KASATERM_SETTINGS_FILE':p('settings.json'),'KASATERM_WINDOW_FILE':p('window.json'),'KASATERM_STUDENTS_DIR':p('students'),'KASATERM_PET_DIR':p('pet'),'KASATERM_DEVICE_FILE':p('device.json'),'KASATERM_COLLAB_ROOT':p('collab'),'KASATERM_KASANET_KEY':p('kasanet.key'),'KASATERM_KASANET':'off','KASATERM_MACHINES':'[]','KASATERM_MACHINE_ID':uuid.uuid4().hex,'KASATERM_SELF_LABEL':name,'KASATERM_AUTORESTORE':'fresh','KASATERM_SOCKET_PATH':p('app.sock'),'KASATERM_NOTIFICATION_PROBE':'1','KASATERM_AUTOQUIT_MS':str(quit_ms),'KASATERM_WINDOW_SIZE':'1000,700','KASATERM_WINDOW_POS':'40,100','KASATERM_NO_FOCUS':'1','KASATERM_TEST_COPY_PATH':p('copy.txt'),**extra}
    with open(d/'launcher.log','w') as log: proc=subprocess.Popen([str(binary)],cwd=d,env=env,stdout=log,stderr=subprocess.STDOUT)
    apps.append(proc); return d,proc
def port(d):
    end=time.monotonic()+30
    while time.monotonic()<end:
        log=d/'kasaterm-app.log'
        found=re.findall(r'HTTP on 127\.0\.0\.1:(\d+)',log.read_text(errors='replace') if log.exists() else '')
        if found:
            assert found[-1]!='8765','fixture must not use the user app port'
            return found[-1]
        time.sleep(.2)
    raise TimeoutError('app did not start')
plan=[]; expected=[]; shots=[]; t=16000
def key(spec,wait=300):
    global t
    plan.append((t,spec)); t+=wait
def dump(label,want): key('ctrl+x',80); key('ctrl+d',450); expected.append((label,want))
def reset(): key('ctrl+u',300)
def shot(name):
    global t
    shots.append((t+400,name)); t+=1400
key('text:cargo t',1500); shot('ghost'); key('right',500); dump('the ghost comes from the other device','cargo test -p source-only'); reset()
key('text:git ch',600); key('tab',1800); shot('menu'); key('text:erry-p',700); key('enter',600); dump('typing narrows and Enter takes it','git cherry-pick '); reset()
key('text:cat src/ma',600); key('tab',1500); key('down'); key('tab',700); dump('files come from the other device','cat src/markdown.rs '); reset()
key('text:cat ㄷㅜ',600); key('tab',1500); dump('a syllable being composed is completed too','cat 두\\ 낱말.txt '); reset()
try:
    src,_=launch('source',t+40000,KASATERM_AUTOSEND='source '+quote(fixture),KASATERM_AUTOSEND_MS='1200')
    source_port=port(src); time.sleep(4)
    with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(f'http://127.0.0.1:{source_port}/term/panes',timeout=10) as r: pane=json.load(r)[0]['id']
    view,viewer=launch('viewer',t+2500,KASATERM_MACHINES=json.dumps([{'label':'source','base':f'http://127.0.0.1:{source_port}'}]),KASATERM_AUTODECKTIP='1',KASATERM_TEST_BOARD_REMOTE='1',KASATERM_TEST_MIRROR_LABEL='source',KASATERM_TEST_MIRROR_PANE=pane,KASATERM_TEST_MIRROR_ROOM='1',KASATERM_AUTOKEYS=';'.join(f'{at}:{spec}' for at,spec in plan),KASATERM_AUTOCAPTURE_MS=','.join(str(at) for at,_ in shots),KASATERM_AUTOCAPTURE_PATH=str(root/'shot.png'))
    viewer.wait(timeout=t/1000+40)
finally:
    for proc in apps:
        if proc.poll() is None:
            proc.terminate()
            try: proc.wait(timeout=5)
            except subprocess.TimeoutExpired: proc.kill(); proc.wait()
for i,(_,name) in enumerate(shots,1):
    made=root/f'shot-{i}.png'
    if made.exists(): made.rename(root/f'{name}.png')
got=state.read_bytes().decode().split('\0')[:-1] if state.exists() else []
failures=[{'case':label,'want':want,'got':have} for (label,want),have in zip(expected,got+[None]*len(expected)) if want!=have]
print(json.dumps({'cases':len(expected),'failures':failures},ensure_ascii=False,indent=2))
assert not failures
print('ALL MIRRORED COMPLETION CASES PASSED',root)
