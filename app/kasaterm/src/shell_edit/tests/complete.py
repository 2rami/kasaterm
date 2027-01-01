"""실제 zsh PTY 로 Tab 완성 목록을 주고받는다 — 후보 묶음, 고른 것 넣기, 낡은 목록 보호, zsh 에 맡기는 경우."""
import base64,fcntl,os,pathlib,pty,re,select,struct,subprocess,tempfile,time,termios
root=pathlib.Path(tempfile.mkdtemp(prefix='kt-complete-',dir='/tmp')).resolve()
source=pathlib.Path(__file__).resolve().parents[1]
work=root/'work'
for d in ('alpha dir','alps','src/deep'): (work/d).mkdir(parents=True)
for f in ('alpha one.txt','alpine.txt','src/main.rs','src/map.rs','solo-file'): (work/f).write_text('')
git=lambda *a: subprocess.run(['git','-c','user.name=t','-c','user.email=t@example.com',*a],cwd=work,check=True,capture_output=True)
git('init','-qb','main'); git('commit','-qm','x','--allow-empty'); git('branch','feature/one'); git('branch','feature/two')
def quote(s): return "'"+str(s).replace("'","'\\''")+"'"
state=root/'state'
fixture=root/'fixture.zsh'
fixture.write_text('''unset HISTFILE
PROMPT='p> '
RPROMPT=''
autoload -Uz compinit && compinit -u -d '''+quote(root/'dump')+'''
_kt_demo() {
  local -a verbs=('start:start the service' 'status:show what runs' 'stop:stop it')
  _arguments '(-v --verbose)'{-v,--verbose}'[say more]' '--color=[when to color]:when:(always auto never)' '1:verb:{_describe verb verbs}'
}
ktdemo() { : }
compdef _kt_demo ktdemo
source '''+quote(source/'zsh.zsh')+'''
source '''+quote(source/'complete.zsh')+'''
_kt_seed() { IFS= read -r -d '' BUFFER < '''+quote(root/'seed')+'''; CURSOR=${#BUFFER} }
_kt_dump() { printf '%s\\0%d\\0' "$BUFFER" "$CURSOR" >> '''+quote(state)+''' }
zle -N _kt_seed; zle -N _kt_dump
bindkey $'\\e[11000~' _kt_dump
bindkey $'\\e[11001~' _kt_seed
''')
master,slave=pty.openpty()
fcntl.ioctl(slave,termios.TIOCSWINSZ,struct.pack('HHHH',24,60,0,0))
env={k:v for k,v in os.environ.items() if not k.startswith(('KASATERM_','CMUX_','ZDOTDIR','GIT_'))}
env.update(TERM='xterm-256color',ZDOTDIR=str(root),LANG='en_US.UTF-8',LC_ALL='en_US.UTF-8')
p=subprocess.Popen(['/bin/zsh','-dfi'],stdin=slave,stdout=slave,stderr=slave,env=env,cwd=work,start_new_session=True)
os.close(slave)
out=bytearray()
def drain(wait=.03):
    end=time.monotonic()+wait
    while time.monotonic()<end:
        if select.select([master],[],[],max(0,end-time.monotonic()))[0]:
            try: out.extend(os.read(master,65536))
            except OSError: break
def send(data): os.write(master,data if isinstance(data,bytes) else data.encode())
seen=0
def current(keys=b''):
    global seen
    send(keys+b'\x1b[11000~')
    until=time.monotonic()+5
    while time.monotonic()<until:
        drain()
        records=(state.read_bytes() if state.exists() else b'').split(b'\0')
        if len(records)>seen+2:
            v=records[seen:seen+2]; seen+=2
            return v[0].decode(),int(v[1])
    raise RuntimeError('ZLE did not respond: '+repr(bytes(out[-1600:])))
ticket=0
REPLY=re.compile(rb'\x1b\]777;kasaterm;complete;(\d+);(\d+);([^\x07]*)\x07')
def tab(text,again=''):
    """글을 치고 Tab — (남은 글, 후보들). 답이 없으면 후보는 None."""
    global ticket
    (root/'seed').write_bytes(text.encode()+b'\0')
    current(b'\x1b[11001~')
    ticket+=1
    start=len(out)
    started=time.monotonic()
    line,_=current(f'\x1b[9002~{ticket}{again}\x1b[201~'.encode())
    took.append(time.monotonic()-started)
    found=[m for m in REPLY.finditer(bytes(out[start:])) if int(m[1])==ticket]
    if not found: return line,None
    raw=base64.b64decode(found[-1][3]).decode()
    asked,*found=raw.split('\x1e')
    assert asked==text,(asked,text)
    return line,[dict(zip(('id','part','kind','sorted','word','about'),r.split('\x1f'))) for r in found]
def choose(rows,word,typed=''):
    row=next(r for r in rows if r['word']==word)
    return current(f"\x1b[9003~{row['id']};{typed.encode().hex()}\x1b[201~".encode())[0]
took=[]
checks=[]
def expect(name,got,want):
    assert got==want,(name,got,want)
    checks.append(name)
words=lambda rows:sorted(r['word'] for r in rows)
try:
    drain(.2); send('source '+quote(fixture)+'\r'); drain(1.0)
    line,rows=tab('ktdemo st')
    expect('described words reach the app',(line,words(rows)),('ktdemo st',['start','status','stop']))
    expect('descriptions come apart from the words',next(r['about'] for r in rows if r['word']=='status'),'show what runs')
    expect('the typed part is reported',{r['part'] for r in rows},{'st'})
    expect('picking inserts with a space',choose(rows,'status'),'ktdemo status ')
    line,rows=tab('ktdemo st')
    expect('typing on narrows before picking',choose(rows,'start'),'ktdemo start ')
    line,rows=tab('ktdemo st')
    send('a'); expect('letters typed since are replaced',choose(rows,'start','a'),'ktdemo start ')
    line,rows=tab('ktdemo st')
    send('zz'); expect('a stale list never edits the line',choose(rows,'start','a'),'ktdemo stzz')
    line,rows=tab('ktdemo --col')
    expect('a single match goes straight in',(line,rows),('ktdemo --color=',[]))
    line,rows=tab('ktdemo --col',again=';list')
    expect('asking again while typing never inserts',(line,words(rows)),('ktdemo --col',['--color']))
    line,rows=tab('ktdemo --color=a')
    expect('values after = are offered alone',words(rows),['always','auto'])
    expect('picking a value keeps the option',choose(rows,'auto'),'ktdemo --color=auto ')
    line,rows=tab('ktdemo --')
    expect('options are described',next(r['about'] for r in rows if r['word']=='--verbose'),'say more')
    line,rows=tab('cat al')
    expect('files and folders are told apart',{r['word']:r['kind'] for r in rows},{'alpha dir':'d','alpha one.txt':'f','alpine.txt':'f','alps':'d'})
    expect('names with spaces are quoted like zsh does',choose(rows,'alpha one.txt'),'cat alpha\\ one.txt ')
    line,rows=tab('cat al')
    expect('a folder ends with a slash',choose(rows,'alps'),'cat alps/')
    line,rows=tab('cat src/ma')
    expect('only the last path part is listed',(words(rows),{r['part'] for r in rows}),(['main.rs','map.rs'],{'ma'}))
    expect('picking keeps the folder',choose(rows,'map.rs'),'cat src/map.rs ')
    line,rows=tab('cat '+str(work)+'/src/ma')
    expect('absolute paths know folders',{r['kind'] for r in rows},{'f'})
    expect('a lone file goes straight in',tab('cat solo'),('cat solo-file ',[]))
    line,rows=tab('git switch feature/')
    expect('git branches come from zsh itself',words(rows),['feature/one','feature/two'])
    expect('a branch goes in whole',choose(rows,'feature/two'),'git switch feature/two ')
    expect('nothing to offer leaves the line alone',tab('ktdemo zzz'),('ktdemo zzz',[]))
    line,rows=tab('echo $HOM')
    expect('variables stay with zsh',rows,None)
    line,rows=tab('print al*.txt')
    expect('globs stay with zsh',rows,None)
    line,rows=tab('gi')
    assert any(r['word']=='git' for r in rows); checks.append('command names are offered')
    send('\x15bindkey "^I" kt-own\r'); drain(.1); send('kt-own() { LBUFFER+=OWN }; zle -N kt-own\r'); drain(.2)
    expect('a custom Tab binding keeps working',tab('ktdemo st'),('ktdemo stOWN',None))
finally:
    print(len(checks),'checks',('slowest %.0fms, median %.0fms'%(max(took)*1e3,sorted(took)[len(took)//2]*1e3) if took else ''))
    p.kill(); p.wait(); os.close(master)
