"""Arranca cada proveedor por separado, dos veces, y busca tirones en una captura independiente (unos 55 s).
Uso: python -I hitch_by_provider.py <framelay-cli.exe> <PresentMon.exe> <pid> <salida.csv> [proveedores]"""
import os,sys,time,csv,io,subprocess as sp
motor,pm=map(os.path.abspath,sys.argv[1:3]);pid,out=sys.argv[3:5];NW=0x08000000
ids=(sys.argv[5] if len(sys.argv)>5 else 'windows-cpu,windows-system,windows-storage,windows-network,nvidia-nvml,windows-d3dkmt,windows-gpu-counters,presentmon').split(',')*2
step=3;cap=sp.Popen([pm,'--output_file',out,'--no_console_stats','--session_name','framelay-verify','--process_id',pid,'--timed',str(4+step*len(ids)),'--terminate_after_timed'],stdout=sp.DEVNULL,stderr=sp.DEVNULL,creationflags=NW)
t0=time.time();ev=[]
for i,p in enumerate(ids):
    time.sleep(max(0,t0+3+i*step-time.time()));ev.append((time.time()-t0,p))
    sp.run([motor,'json','--seconds','1','--pid',pid,'--only',p],stdout=sp.DEVNULL,creationflags=NW)
cap.wait();d=open(out,'rb').read();txt=d.decode('utf-16' if d[:2]==b'\xff\xfe' else 'utf-8-sig')
f=[(float(r['TimeInMs'])/1000,float(r['MsBetweenPresents'])) for r in csv.DictReader(io.StringIO(txt)) if r['MsBetweenPresents'] not in('NA','')]
for t,p in sorted(ev,key=lambda x:x[1]):
    x=[m for a,m in f if t-0.2<=a<t+step-0.2];print(f'{p:<22} t={t:5.1f}  máx {max(x):6.2f} ms  >12 ms: {sum(m>12 for m in x)}')
