import sys
import json,os,pathlib,struct,subprocess,tempfile,time,zlib
if sys.platform != 'darwin':
    raise SystemExit('This fixture uses the macOS AppKit input path')
root=pathlib.Path(tempfile.mkdtemp(prefix='kt-preview-frame-',dir='/tmp'))
print('artifacts:',root,flush=True)
repo=pathlib.Path(__file__).resolve().parents[5]
binary=pathlib.Path(os.environ.get('CARGO_TARGET_DIR',str(pathlib.Path(__file__).resolve().parents[5]/'target')))/'debug/kasaterm'
def chunk(kind,data):return struct.pack('!I',len(data))+kind+data+struct.pack('!I',zlib.crc32(kind+data)&0xffffffff)
# Wider than the window at any display scale (1-2.5), so the picture window opens at the 85% fit, not its own size.
w,h=2560,1440
colors=[bytes((240,40,40,255)),bytes((40,230,40,255)),bytes((40,40,240,255)),bytes((245,245,245,255))]
raw=b''.join(b'\0'+colors[(y>=h//2)*2]*(w//2)+colors[(y>=h//2)*2+1]*(w//2) for y in range(h))
png=root/'quadrants.png'
png.write_bytes(b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('!2I5B',w,h,8,6,0,0,0))+chunk(b'IDAT',zlib.compress(raw))+chunk(b'IEND',b''))
base={k:v for k,v in os.environ.items() if not k.startswith(('KASATERM_','CMUX_'))}
base.pop('NO_COLOR',None)
reports=[]
for kind in ['image','video']:
 case=root/kind;case.mkdir()
 (case/'settings.json').write_text(json.dumps({'lid_away':False,'sidebar_body':'map'}))
 env={**base,'TMPDIR':str(case),'KASATERM_SESSION_FILE':str(case/'session.json'),'KASATERM_SETTINGS_FILE':str(case/'settings.json'),'KASATERM_WINDOW_FILE':str(case/'window.json'),'KASATERM_STUDENTS_DIR':str(case/'students'),'KASATERM_PET_DIR':str(case/'pet'),'KASATERM_DEVICE_FILE':str(case/'device.json'),'KASATERM_COLLAB_ROOT':str(case/'collab'),'KASATERM_KASANET_KEY':str(case/'kasanet.key'),'KASATERM_KASANET':'off','KASATERM_MACHINES':'[]','KASATERM_AUTORESTORE':'fresh','KASATERM_SOCKET_PATH':str(case/'app.sock'),'KASATERM_NOTIFICATION_PROBE':'1','KASATERM_AUTOQUIT_MS':'32000','KASATERM_WINDOW_SIZE':'1000,700','KASATERM_WINDOW_POS':'40,100','KASATERM_NO_FOCUS':'1','KASATERM_NO_AUTOSUGGEST':'1','KASATERM_INLINE_RESULT_DIR':str(case/'images'),'KASATERM_INLINE_MEDIA_DIR':str(case/'media'),'KASATERM_TEST_PREVIEW_FRAME_REPORT':str(case/'frame.json'),'KASATERM_AUTOCAPTURE_MS':'15000','KASATERM_AUTOCAPTURE_PATH':str(case/'resized.png')}
 if kind=='image':
  # The picture opens from a modifier-click on its path, the same window a result card opens.
  block='\n결과: '+str(png)+'\n'
 else:
  block=subprocess.check_output([str(binary),'--inline-media','--block',str(repo/'app/kasaterm/src/media_player/fixtures/quadrants.mp4')],env=env,text=True)
 (case/'block.txt').write_text(block)
 show=case/'show.sh';show.write_text("printf '\\033[2J\\033[H'\ncat '"+str(case/'block.txt')+"'\n")
 env['KASATERM_AUTOSEND']='bash '+str(show);env['KASATERM_AUTOSEND_MS']='1000'
 # Cards start hidden; the fixture checks the preview, not the eye button.
 env['KASATERM_TEST_CARDS_SHOWN']='1'
 # Both open fitted into 85% of the window at their own ratio. The picture closes from its button, the clip from a backdrop click.
 if kind=='image':env['KASATERM_AUTOCLICKS']='cmd:quadrants.png;drag:@300,80>@350,110;drag:@974,668>@934,628;native:@911,113'
 else:env['KASATERM_AUTOCLICKS']='native:@505,239;drag:@300,110>@350,140;drag:@974,641>@934,601;native:@40,400'
 env['KASATERM_AUTOCLICKS_MS']='5000';env['KASATERM_AUTOCLICKS_GAP_MS']='3000'
 # All interactions finish before capture; slow debug PNG writes cannot reorder a later drag.
 env['KASATERM_AUTOCAPTURE_MS']='12500'
 snapshots=[];last=object()
 with (case/'launcher.log').open('w') as log:
  proc=subprocess.Popen([str(binary)],cwd=case,env=env,stdout=log,stderr=subprocess.STDOUT)
  (case/'pid').write_text(str(proc.pid))
  until=time.monotonic()+55
  try:
   while proc.poll() is None and time.monotonic()<until:
    try:
     state=json.loads((case/'frame.json').read_text())
     if state!=last:snapshots.append(state);last=state
    except (FileNotFoundError,json.JSONDecodeError):pass
    time.sleep(.08)
   if proc.poll() is None:raise TimeoutError(kind)
  finally:
   if proc.poll() is None:
    proc.terminate()
    try:proc.wait(timeout=5)
    except subprocess.TimeoutExpired:proc.kill();proc.wait()
 assert proc.returncode==0,(kind,proc.returncode)
 (case/'states.json').write_text(json.dumps(snapshots,indent=2))
 visible=[s for s in snapshots if s and s.get('kind')==kind and s.get('ready')]
 near=lambda a,b:all(abs(x-y)<2 for x,y in zip(a,b))
 expect=[[75,60.94,850,578.12],[125,90.94,850,578.12],[125,90.94,810,538.12]] if kind=='image' else [[75,87.5,850,525],[125,117.5,850,525],[125,117.5,810,485]]
 checks={
  'loaded':bool(visible),
  'default_size':any(near(s['frame'],expect[0]) for s in visible),
  'title_drag_moves':any(near(s['frame'],expect[1]) for s in visible),
  'corner_drag_resizes':any(near(s['frame'],expect[2]) for s in visible),
  'same_session':len({s['generation'] for s in visible})==1,
  'closed':bool(snapshots) and snapshots[-1] is None,
  'capture_exists':(case/'resized.png').exists(),
 }
 if kind=='video':checks['video_decoded']=any(s.get('decoded') for s in visible)
 report={'kind':kind,'checks':checks};reports.append(report)
 print(json.dumps(report),flush=True)
 (case/'checks.json').write_text(json.dumps(report,indent=2))
 assert all(checks.values()),report
(root/'success.json').write_text(json.dumps(reports,indent=2))
print('ALL PREVIEW FRAME UI CASES PASSED',root,flush=True)
