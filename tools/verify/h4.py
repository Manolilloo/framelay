"""Verificación real de H4: detección, perfiles, teclas globales y configuración en caliente (~60 s).
Uso: python -I h4.py <framelay-cli.exe> <PresentMon.exe> <pid del juego>
Usa las teclas F13-F20 y solo las envía si el motor las ha registrado. No cambia la ventana activa."""
import sys,os,time,json,threading,subprocess as sp,ctypes as C,csv,io,shutil
from ctypes import wintypes as W
motor,pm=map(os.path.abspath,sys.argv[1:3]);pid=int(sys.argv[3]);U=C.WinDLL('user32',use_last_error=True);K=C.WinDLL('kernel32')
D=os.path.abspath('target/out/h4');shutil.rmtree(D,ignore_errors=True);os.makedirs(D);CFG=D+'/config.toml';NW=0x08000000;NG=0x200
bad=0
def ok(name,c,extra=''):
    global bad;bad+=not c;print('OK ' if c else 'MAL',name,extra,flush=True)
KEYS=dict(toggle_overlay=13,next_page=14,next_profile=15,toggle_graphs=16,toggle_extra_monitoring=17,restart_presentation=18,hide_overlay=19,show_overlay=20)
def cfg(keys=KEYS,extra='',refresh=''):
    return 'version = 1\n# comentario propio\n[global]\n'+refresh+'pages = [{ name = "A", metrics = ["Performance.FPS","GPU.Power"] }, { name = "B", metrics = ["CPU.Usage.Total"] }]\n[global.hotkeys]\n'+''.join(f'{a} = "F{n}"\n' for a,n in keys.items())+extra
def write(t):open(CFG,'w',encoding='utf8').write(t)
class Run:
    def __init__(s,*a):
        s.t0=time.time();s.p=sp.Popen([motor,'run','--json','--no-logs','--config',CFG,*a],stdout=sp.PIPE,stderr=sp.STDOUT,creationflags=NW|NG,encoding='utf8',errors='replace');s.v=[];threading.Thread(target=s.read,daemon=True).start()
    def read(s):
        for l in s.p.stdout:
            try:s.v.append((time.time(),json.loads(l)))
            except ValueError:print('  >',l.strip())
    def until(s,f,t=5):
        end=time.time()+t
        while time.time()<end:
            if s.v and f(s.v[-1][1]):return s.v[-1]
            time.sleep(.01)
    def now(s):return s.v[-1][1]
    def stop(s):
        # El hijo tiene consola propia: hay que unirse a ella para enviarle Ctrl+Inter
        t=time.time();K.FreeConsole();K.AttachConsole(s.p.pid);K.SetConsoleCtrlHandler(None,1);K.GenerateConsoleCtrlEvent(1,s.p.pid)
        try:c=s.p.wait(10)
        finally:K.FreeConsole();K.AttachConsole(-1)
        return c,time.time()-t
    def cpu(s,sec=8):
        # Ciclos: el tiempo de CPU de Windows avanza en saltos de 15,6 ms, demasiado gruesos aquí
        def q():
            v=C.c_uint64();K.QueryProcessCycleTime(W.HANDLE(int(s.p._handle)),C.byref(v));return v.value/1e6
        a,b=q(),time.time();time.sleep(sec);return (q()-a)/(time.time()-b)
def press(n):
    U.keybd_event(0x6F+n,0,0,0);U.keybd_event(0x6F+n,0,2,0)
def free(n):
    r=U.RegisterHotKey(None,1,0x4000,0x6F+n)
    if r:U.UnregisterHotKey(None,1)
    return bool(r)
write(cfg())
out=D+'/frames.csv';cap=sp.Popen([pm,'--output_file',out,'--no_console_stats','--session_name','framelay-verify','--process_id',str(pid),'--no_track_gpu'],stdout=sp.DEVNULL,stderr=sp.DEVNULL,creationflags=NW);c0=time.time();ev=[]
def mark(n):ev.append((n,round(time.time()-c0,1)))
time.sleep(3)
try:
    mark('arranque');r=Run();s=r.until(lambda s:s['app'] and s['app']['game'],4)
    fg=W.DWORD();U.GetWindowThreadProcessId(U.GetForegroundWindow(),C.byref(fg))
    print('   ventana activa: PID',fg.value,'| estado:',{k:r.now()[k] for k in('app','profile','visible')})
    if fg.value==pid:ok('detecta el juego en primer plano',bool(s) and s[1]['app']['pid']==pid,s and f"{s[1]['app']['game']} en {s[0]-r.t0:.2f} s")
    else:print('NO COMPROBADO: el juego no está en primer plano; se pregunta por su PID')
    t=sp.run([motor,'app','--pid',str(pid),'--config',CFG],capture_output=True,encoding='utf8').stdout;ok('el proceso se reconoce como juego','Juego: sí' in t,[l for l in t.splitlines() if l.startswith('Juego')])
    hk={h['action']:h for h in r.now()['hotkeys']};ok('las 8 teclas quedan registradas',len(hk)==8 and not any(h['problem'] for h in hk.values()),[h for h in hk.values() if h['problem']])
    lat=[]
    def act(name,f):
        if hk[name]['problem']:return ok(name,False,'no registrada')
        t=time.time();press(KEYS[name]);x=r.until(f,2);ok('tecla '+name,bool(x));x and lat.append(x[0]-t);time.sleep(.15)
    act('next_page',lambda s:s['page']['name']=='B');act('next_page',lambda s:s['page']['name']=='A')
    act('toggle_graphs',lambda s:s['graphs']);act('toggle_extra_monitoring',lambda s:s['extra_monitoring']);act('restart_presentation',lambda s:s['presentation']==1)
    act('hide_overlay',lambda s:not s['visible']);act('show_overlay',lambda s:s['visible']);act('toggle_overlay',lambda s:not s['visible']);act('toggle_overlay',lambda s:s['visible'])
    print(f"   respuesta a la tecla: máximo {max(lat)*1000:.0f} ms")
    mark('2ª instancia');q=Run();x=q.until(lambda s:len(s['hotkeys'])==8,4);ok('segunda instancia: explica el conflicto',bool(x) and all(h['problem'] for h in x[1]['hotkeys']),x and x[1]['hotkeys'][0]['problem'])
    q.stop();time.sleep(.3);press(14);ok('la primera conserva sus teclas',bool(r.until(lambda s:s['page']['name']=='B',2)));press(14)
    # configuración en caliente
    write(cfg()+'\nroto');x=r.until(lambda s:s['config_error'],3);ok('archivo con error: avisa y conserva lo anterior',bool(x) and len(x[1]['hotkeys'])==8,x and x[1]['config_error'].splitlines()[0])
    k2=dict(KEYS);k2['toggle_graphs']=21;del k2['toggle_extra_monitoring'];write(cfg(k2));x=r.until(lambda s:not s['config_error'] and len(s['hotkeys'])==7,3)
    ok('archivo corregido: aplica las teclas nuevas y libera las viejas',bool(x) and free(16) and free(17) and not free(21))
    # perfil para el juego, desde la consola
    U.GetWindowThreadProcessId(U.GetForegroundWindow(),C.byref(fg));t=sp.run([motor,'app','--pid',str(fg.value)],capture_output=True,encoding='utf8').stdout;exe=t.splitlines()[0].split(': ')[1].split('  (')[0];print('   perfil de prueba para',exe);c=sp.run([motor,'profiles','--config',CFG,'add','Prueba',exe],capture_output=True,encoding='utf8')
    x=r.until(lambda s:s['profile']=='Prueba',3)
    ok('perfil creado en marcha y aplicado a la aplicación activa',bool(x),r.now()['app'])
    ok('conserva los comentarios del archivo','# comentario propio' in open(CFG,encoding='utf8').read())
    if x:
        press(15);y=r.until(lambda s:s['profile']=='Global' and s['manual_profile'],2);ok('tecla next_profile',bool(y));press(15);ok('y vuelve al automático',bool(r.until(lambda s:s['profile']=='Prueba' and not s['manual_profile'],2)))
        sp.run([motor,'profiles','--config',CFG,'remove','Prueba'],capture_output=True);ok('perfil borrado: vuelve al global',bool(r.until(lambda s:s['profile']=='Global',3)))
    # consumo según lo que se muestra
    write(cfg());r.until(lambda s:len(s['hotkeys'])==8,3)
    if r.now()['extra_monitoring']:press(17);r.until(lambda s:not s['extra_monitoring'],2)
    time.sleep(1);a=r.cpu();press(19);r.until(lambda s:not s['visible'],2);b=r.cpu();press(20);press(17);r.until(lambda s:s['extra_monitoring'],2);d=r.cpu()
    print(f"   CPU del motor (millones de ciclos por segundo; un núcleo son unos 5000): página de 2 métricas {a:.2f} | oculto {b:.2f} | todo {d:.2f}");ok('consultar menos cuesta menos',b<=a<d)
    mark('parada');code,t=r.stop();ok('cierre ordenado',code==0,f'{t:.1f} s');ok('libera todas las teclas',all(free(n) for n in range(13,22)))
    ok('no crea archivos de más',sorted(f for f in os.listdir(D) if f!='frames.csv')==['config.toml','config.toml.bak'],os.listdir(D))
finally:
    for p in [v for v in globals().values() if isinstance(v,Run)]:
        if p.p.poll() is None:p.p.kill()
    time.sleep(1.5);sp.run([pm,'--session_name','framelay-verify','--terminate_existing_session'],capture_output=True,creationflags=NW);cap.wait(10)
b=open(out,'rb').read();rows=[x for x in csv.DictReader(io.StringIO(b.decode('utf-16' if b[:2]==b'\xff\xfe' else 'utf-8-sig'))) if x['MsBetweenPresents'] not in('NA','')]
f=[(float(x['TimeInMs'])/1000,float(x['MsBetweenPresents'])) for x in rows];p=[(round(t,1),round(m,1)) for t,m in f if m>25]
print('   eventos',ev);ok('sin tirones de más de 25 ms',len(f)>1000 and not p,f'{len(f)} fotogramas, máximo {max(m for _,m in f):.1f} ms {p[:8]}')
print('TODO BIEN' if not bad else f'{bad} FALLOS')
