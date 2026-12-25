"""Fallos reales provocados con un juego en marcha (unos 55 s). Solo termina procesos que ha iniciado este script.
Uso: python -I robustness.py <framelay-cli.exe> <PresentMon.exe> <pid> <salida.csv>"""
import os,sys,time,csv,io,json,tempfile,subprocess as sp
motor,pm=map(os.path.abspath,sys.argv[1:3]);pid,out=sys.argv[3:5];NW=0x08000000;SES='framelay-frames'
def ps(c):return sp.run(['powershell','-NoProfile','-Command',c],capture_output=True,text=True,errors='replace',creationflags=NW).stdout.strip()
def child(parent):
    o=ps(f"(Get-CimInstance Win32_Process -Filter 'ParentProcessId={parent}'|Where-Object Name -like 'PresentMon*').ProcessId");return int(o.split()[0]) if o else None
def alive(p):return str(p) in sp.run(['tasklist','/FI',f'PID eq {p}','/NH'],capture_output=True,text=True,errors='replace',creationflags=NW).stdout
def session():return SES in sp.run(['logman','query','-ets'],capture_output=True,text=True,errors='replace',creationflags=NW).stdout
ok=True
def check(n,c,x=''):
    global ok;ok&=bool(c);print('OK ' if c else 'MAL',n,x)
cap=sp.Popen([pm,'--output_file',out,'--no_console_stats','--session_name','framelay-verify','--process_id',pid,'--timed','55','--terminate_after_timed'],stdout=sp.DEVNULL,stderr=sp.DEVNULL,creationflags=NW);time.sleep(2)
# A: muere PresentMon -> se reinicia solo
log=tempfile.TemporaryFile();a=sp.Popen([motor,'record','--seconds','14','--pid',pid,'--filter','performance.fps'],stdout=log,creationflags=NW);time.sleep(4)
c1=child(a.pid);t=time.time();sp.run(['taskkill','/F','/PID',str(c1)],capture_output=True,creationflags=NW)
# B: segunda instancia a la vez
b=sp.run([motor,'providers','--only','presentmon','--seconds','1'],capture_output=True,creationflags=NW).stdout.decode('utf8');check('segunda instancia explicada','otra instancia' in b)
a.wait();log.seek(0);r=[json.loads(l) for l in log.read().decode().splitlines()];k='app:target/Performance.FPS'
back=[x['unix']-t for x in r if x['unix']>t+1.2 and k in x];check('FPS tras matar PresentMon',back,f'vuelven a los {back[0]:.1f} s' if back else '')
check('hueco sin ceros',all(x.get(k,1)>0 for x in r));check('sin sesión huérfana al cerrar bien',not session())
# C: cierre brusco del motor
a=sp.Popen([motor,'record','--seconds','30','--pid',pid],stdout=sp.DEVNULL,creationflags=NW);time.sleep(3);c=child(a.pid);a.kill();time.sleep(1)
check('PresentMon muere con el motor',c and not alive(c));print('    ¿sesión huérfana tras el cierre brusco?',session())
j=json.loads(sp.run([motor,'json','--seconds','4','--pid',pid,'--only','presentmon'],capture_output=True,creationflags=NW).stdout.decode())
check('el siguiente arranque mide FPS',any(s['metric']=='Performance.FPS' and s['status']=='valid' for s in j['sensors']));check('y limpia la sesión',not session())
# D: consumo
d=sp.Popen([motor,'providers','--seconds','15'],stdout=sp.PIPE,creationflags=NW);time.sleep(3);c=child(d.pid)
q=lambda:[float(x.replace(',','.')) for x in ps(f"$p=Get-Process -Id {c};$p.CPU;$p.PrivateMemorySize64/1MB").split()]
x=q();t=time.time();time.sleep(9);y=q();dt=time.time()-t;print(d.communicate()[0].decode('utf8'));print(f'PresentMon: {(y[0]-x[0])/dt/os.cpu_count()*100:.3f} % de CPU total, {y[1]:.1f} MiB privados')
cap.wait();z=open(out,'rb').read();z=z.decode('utf-16' if z[:2]==b'\xff\xfe' else 'utf-8-sig')
f=sorted((float(r['MsBetweenPresents']) for r in csv.DictReader(io.StringIO(z)) if r['MsBetweenPresents'] not in('NA','')),reverse=True)
check('sin tirones de más de 25 ms',f[0]<25,f'{len(f)} fotogramas, los más lentos: {f[:4]}');print('TODO OK' if ok else 'HAY FALLOS')
