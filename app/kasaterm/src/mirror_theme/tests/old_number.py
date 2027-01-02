"""앱 둘 — 거울이 쓰는 번호로 이 기기의 옛 하네스가 말해도 거울에 앉은 캐릭터가 흔들리지 않는다."""
import json,os,pathlib,re,subprocess,sys,tempfile,time,urllib.request,uuid
if sys.platform != 'darwin': raise SystemExit('This fixture launches the macOS app')
root=pathlib.Path(tempfile.mkdtemp(prefix='kt-old-number-',dir='/tmp')).resolve()
print('artifacts:',root,flush=True)
built=pathlib.Path(os.environ.get('CARGO_TARGET_DIR',str(pathlib.Path(__file__).resolve().parents[5]/'target')))/'debug'
binary=pathlib.Path(os.environ.get('KASATERM_TEST_BINARY',str(built/'kasaterm'))); cli=built/'kasaterm-cli'
base={k:v for k,v in os.environ.items() if not k.startswith(('KASATERM_','CMUX_','CLAUDE'))}
apps=[]
def conversation(name):
    record=root/name/f'{uuid.uuid4()}.jsonl'; record.parent.mkdir()
    record.write_text(json.dumps({'type':'user','cwd':str(root),'message':{'role':'user','content':name}})+'\n')
    return record
def launch(name,cast,**extra):
    d=root/name; (d/'collab/sessions').mkdir(parents=True); (d/'settings.json').write_text('{}')
    (d/'collab/sessions/session_characters.json').write_text(json.dumps({record.stem:who for record,who in cast.items()}))
    p=lambda n:str(d/n)
    env={**base,'TMPDIR':str(d),'NO_PROXY':'127.0.0.1,localhost','KASATERM_SESSION_FILE':p('session.json'),'KASATERM_SETTINGS_FILE':p('settings.json'),'KASATERM_WINDOW_FILE':p('window.json'),'KASATERM_STUDENTS_DIR':p('students'),'KASATERM_PET_DIR':p('pet'),'KASATERM_DEVICE_FILE':p('device.json'),'KASATERM_COLLAB_ROOT':p('collab'),'KASATERM_KASANET_KEY':p('kasanet.key'),'KASATERM_KASANET':'off','KASATERM_MACHINES':'[]','KASATERM_MACHINE_ID':uuid.uuid4().hex,'KASATERM_SELF_LABEL':name,'KASATERM_AUTORESTORE':'fresh','KASATERM_SOCKET_PATH':p('app.sock'),'KASATERM_NOTIFICATION_PROBE':'1','KASATERM_AUTOQUIT_MS':'60000','KASATERM_WINDOW_SIZE':'1000,700','KASATERM_WINDOW_POS':'40,100','KASATERM_NO_FOCUS':'1',**extra}
    with open(d/'launcher.log','w') as log: apps.append(subprocess.Popen([str(binary)],cwd=d,env=env,stdout=log,stderr=subprocess.STDOUT))
    return d,env
def wait(what,probe,limit=30):
    end=time.monotonic()+limit
    while time.monotonic()<end:
        if got:=probe(): return got
        time.sleep(.2)
    raise TimeoutError(what)
def port(d):
    log=d/'kasaterm-app.log'
    found=re.findall(r'HTTP on 127\.0\.0\.1:(\d+)',log.read_text(errors='replace') if log.exists() else '')
    assert '8765' not in found,'fixture must not use the user app port'
    return found[-1] if found else None
def ask(env,*args,pane=None):
    out=subprocess.run([str(cli),*args],env={**env,**({'KASATERM_PANE_ID':pane} if pane else {})},capture_output=True,text=True,timeout=20)
    return out
def tabs(env):
    try: rooms=json.loads(ask(env,'where','--json').stdout)['result']['rooms']
    except (ValueError,KeyError): return []
    return [(room['view_of'],tab) for room in rooms for cell in room['cells'] for tab in cell['tabs']]
try:
    live,old=conversation('live'),conversation('old') # 가짜 claude 는 셰임을 거치지 않아 원본의 자리는 빈 채로 있다
    src,source=launch('source',{},KASATERM_AUTOSTUDENT='니지',KASATERM_AUTOSTUDENT_MS='1200')
    source_port=wait('source did not start',lambda:port(src)); time.sleep(5)
    with urllib.request.build_opener(urllib.request.ProxyHandler({})).open(f'http://127.0.0.1:{source_port}/term/panes',timeout=10) as r: pane=json.load(r)[0]['id']
    ask(source,'bind-transcript',str(live),pane=pane); ask(source,'board','--local')
    view,env=launch('viewer',{old:'츠유'},KASATERM_MACHINES=json.dumps([{'label':'source','base':f'http://127.0.0.1:{source_port}'}]),KASATERM_AUTODECKTIP='1',KASATERM_TEST_BOARD_REMOTE='1',KASATERM_TEST_MIRROR_LABEL='source',KASATERM_TEST_MIRROR_PANE=pane,KASATERM_TEST_MIRROR_ROOM='1')
    mirror=wait('the mirror did not open',lambda:next((tab['surface'] for of,tab in tabs(env) if of),None)); time.sleep(3)
    seated=lambda:next((tab.get('character') for _,tab in tabs(env) if tab['surface']==mirror),None)
    time.sleep(4); before=seated()
    bound=ask(env,'bind-transcript',str(old),pane=mirror)
    seen=[]
    end=time.monotonic()+8
    while time.monotonic()<end:
        ask(env,'board','--local'); seen.append(seated()); time.sleep(.05)
finally:
    for proc in apps:
        if proc.poll() is None:
            proc.terminate()
            try: proc.wait(timeout=5)
            except subprocess.TimeoutExpired: proc.kill(); proc.wait()
stray=sorted({str(s) for s in seen if s!=before})
changes=sum(a!=b for a,b in zip([before]+seen,seen))
print(json.dumps({'mirror':mirror,'before':before,'bind':(bound.stdout+bound.stderr).strip()[-200:],'looks':len(seen),'changes':changes,'stray':stray},ensure_ascii=False))
assert changes==0,'the mirror changed who it shows'
print('A MIRROR KEEPS ITS CHARACTER',root)
