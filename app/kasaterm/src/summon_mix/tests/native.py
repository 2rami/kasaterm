"""Summon twice in an isolated app with synthetic accounts and fake harnesses; check the harnesses mix."""
import json
import os
from pathlib import Path
import shlex
import socket
import subprocess
import sys
import tempfile
import time

ROOT=Path(__file__).resolve().parents[5]
TARGET=Path(os.environ.get('CARGO_TARGET_DIR',ROOT/'target'))
BIN=TARGET/'debug/kasaterm'
CLI=TARGET/'debug/kasaterm-cli'
RUN=Path(tempfile.mkdtemp(prefix='kt-mix-',dir='/tmp'))


def rpc(method,params):
    with socket.socket(socket.AF_UNIX) as s:
        s.settimeout(15)
        s.connect(str(RUN/'app.sock'))
        s.sendall((json.dumps({'id':'fixture','method':method,'params':params})+'\n').encode())
        r=json.loads(s.makefile('rb').readline())
    assert r['ok'],r
    return r['result']


def row(id,used):
    return {'id':id,'label':id,'logged_in':True,'usage':used,'usage_stale':False,'usage_state':'ready'}


def until(check,seconds,why):
    end=time.monotonic()+seconds
    while not (hit:=check()):
        assert time.monotonic()<end,why()
        time.sleep(.2)
    return hit


def launches():
    return [json.loads(p.read_text()) for p in sorted(RUN.glob('launch-*.json'))]


def main():
    for folder in ['home','tmp','collab','bin']:
        (RUN/folder).mkdir()
    # The fake harness must show up as `claude`/`codex` in the process table, like the real binaries.
    # A copied system binary is killed by macOS, so build a tiny one.
    for name in ['claude','codex']:
        subprocess.run(['cc','-x','c','-o',str(RUN/'bin'/name),'-'],input=b'#include <unistd.h>\nint main(void){sleep(600);return 0;}\n',check=True)
    (RUN/'settings.json').write_text(json.dumps({'shim_inject':True,'claude_persona':False}))
    fixture={'agents':{'preferred_agent':'codex'},'claude':{'account':'acct-4','codex_account':'',
        'accounts':[row('acct-4',2)],'codex_accounts':[row('',10)]}}
    choices=RUN/'collab/choices.json'
    choices.write_text(json.dumps(fixture))
    env={k:v for k,v in os.environ.items() if k in {'USER','LOGNAME','LANG','PATH'}}
    env.update(HOME=str(RUN/'home'),KASATERM_SESSION_FILE=str(RUN/'session.json'),KASATERM_SETTINGS_FILE=str(RUN/'settings.json'),
        KASATERM_WINDOW_FILE=str(RUN/'window.json'),KASATERM_SOCKET_PATH=str(RUN/'app.sock'),KASATERM_DEVICE_FILE=str(RUN/'device.json'),
        KASATERM_STUDENTS_DIR=str(RUN/'students'),KASATERM_PET_DIR=str(RUN/'pet'),KASATERM_COLLAB_ROOT=str(RUN/'collab'),
        KASATERM_KASANET='off',KASATERM_MACHINES='[]',KASATERM_CWD=str(RUN),KASATERM_SHELL='/bin/sh',
        KASATERM_AUTORESTORE='fresh',KASATERM_AUTOQUIT_MS='90000',KASATERM_WINDOW_SIZE='1400,800',
        KASATERM_TEST_ACCOUNT_CHOICES=str(choices),TMPDIR=str(RUN/'tmp')+'/')
    log=(RUN/'app.log').open('wb')
    app=subprocess.Popen([str(BIN)],env=env,cwd=RUN,stdout=log,stderr=subprocess.STDOUT)
    summons=[]
    try:
        until(lambda:(RUN/'app.sock').exists() and app.poll() is None,25,lambda:'app socket never appeared')
        shim=until(lambda:next(iter((RUN/'runtime').glob('kasaterm-shim-*')),None),10,lambda:'no shim folder')
        assert shim.is_relative_to(RUN)
        for name in ['claude','codex']:
            (shim/name).write_text('#!'+sys.executable+'\n'+f'''import json,os
from pathlib import Path
keys=['KASATERM_AUTO_ACCOUNT_PROVIDER','KASATERM_AUTO_ACCOUNT_ID']
Path({str(RUN)!r},f'launch-{{os.getpid()}}.json').write_text(json.dumps(dict({{k:os.environ.get(k) for k in keys}},harness={name!r})))
os.execv({str(RUN/'bin'/name)!r},[{name!r}])
''')
            (shim/name).chmod(0o700)

        def pane():
            return rpc('surface.split',{'direction':'right','from':'%0','focus':False})['surface']['id']

        # Two Codex panes the person opened by hand: no plan was issued for them, only the live count sees them.
        for _ in range(2):
            rpc('surface.launch',{'surface_id':pane(),'command':f"{shlex.quote(str(CLI))} account-run codex @default -- codex"})
        until(lambda:len(launches())==2,10,lambda:launches())
        time.sleep(1)

        def summon(brief):
            p=subprocess.Popen([str(CLI),'summon','--cwd',str(RUN),brief],env=dict(env,KASATERM_PANE_ID='%0'),
                stdout=subprocess.DEVNULL,stderr=subprocess.PIPE,text=True)
            summons.append(p)
            line=p.stderr.readline()
            assert line.startswith('[summon] '),line
            return line.split()[1]

        picks=[]
        for brief in ['first','second','third']:
            before=len(launches())
            picks.append(summon(brief))
            until(lambda:len(launches())==before+1,10,lambda:launches())
        # first: Claude 0 vs Codex 2 -> claude. second: 1 vs 2 -> claude. third: 2 vs 2 -> preferred codex.
        assert picks==['claude','claude','codex'],picks
        harnesses=[l['harness'] for l in launches()[2:]]
        assert sorted(harnesses)==sorted(picks),(harnesses,picks)

        fixture['agents']['summon_mix']=False
        choices.write_text(json.dumps(fixture))
        assert rpc('agent.plan',{'peek':True})['provider']=='codex','mixing off keeps the preferred harness'
        fixture['agents']['summon_mix']=True
        fixture['agents']['preferred_agent']='claude'
        choices.write_text(json.dumps(fixture))
        assert rpc('agent.plan',{'peek':True})['provider']=='claude','a tie follows the preferred harness'
        rpc('surface.capture',{'surface_id':'','path':str(RUN/'window.png'),'max_width':1400})
        report={'ok':True,'rig':str(RUN),'summon_picks':picks,'launched':harnesses,'real_provider_calls':0}
        (RUN/'report.json').write_text(json.dumps(report,indent=2))
        print(json.dumps(report),flush=True)
    finally:
        for p in summons:
            if p.poll() is None:
                p.terminate()
            p.wait(timeout=10)
        if app.poll() is None:
            app.terminate()
        app.wait(timeout=10)
        log.close()


if __name__=='__main__': main()
