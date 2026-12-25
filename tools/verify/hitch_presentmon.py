"""Compara variantes de arranque de PresentMon (unos 43 s). Uso: python -I hitch_presentmon.py <PresentMon.exe> <pid> <salida.csv>"""
import os,sys,time,csv,io,subprocess as sp
pm=os.path.abspath(sys.argv[1]);pid,out=sys.argv[2:4];NW=0x08000000;step=3
V={'completo':['--no_track_input'],'sin GPU':['--no_track_input','--no_track_gpu'],'sin GPU ni pantalla':['--no_track_input','--no_track_gpu','--no_track_display'],'solo el proceso':['--no_track_input','--process_id',pid]}
seq=list(V)*3
def run(o,*a):return [pm,*a,'--no_console_stats','--session_name',o,'--terminate_after_timed']
cap=sp.Popen(run('framelay-verify','--output_file',out,'--process_id',pid,'--timed',str(4+step*len(seq))),stdout=sp.DEVNULL,stderr=sp.DEVNULL,creationflags=NW)
t0=time.time();ev=[]
for i,v in enumerate(seq):
    time.sleep(max(0,t0+3+i*step-time.time()));ev.append((time.time()-t0,v))
    sp.run(run('framelay-verify2','--output_stdout','--timed','1',*V[v]),stdout=sp.DEVNULL,stderr=sp.DEVNULL,creationflags=NW)
cap.wait();d=open(out,'rb').read();txt=d.decode('utf-16' if d[:2]==b'\xff\xfe' else 'utf-8-sig')
f=[(float(r['TimeInMs'])/1000,float(r['MsBetweenPresents'])) for r in csv.DictReader(io.StringIO(txt)) if r['MsBetweenPresents'] not in('NA','')]
for v in V:print(f'{v:<22}',' '.join(f'{max(m for a,m in f if t-0.2<=a<t+step-0.2):7.2f}' for t,p in ev if p==v),'ms máx')
