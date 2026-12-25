"""¿Arrancar o parar el motor provoca tirones? Captura independiente de unos 45 s con tres ciclos.
Uso: python -I hitch.py <framelay-cli.exe> <PresentMon.exe> <pid> <salida.csv>"""
import os,sys,time,csv,io,subprocess as sp
motor,pm=map(os.path.abspath,sys.argv[1:3]);pid,out=sys.argv[3:5];NW=0x08000000
cap=sp.Popen([pm,'--output_file',out,'--no_console_stats','--session_name','framelay-verify','--process_id',pid,'--timed','42','--terminate_after_timed'],stdout=sp.DEVNULL,stderr=sp.DEVNULL,creationflags=NW)
t0=time.time();ev=[]
for at in (8,20,32):
    time.sleep(max(0,t0+at-time.time()));ev.append(('arranque',time.time()-t0))
    sp.run([motor,'json','--seconds','5','--pid',pid],stdout=sp.DEVNULL,creationflags=NW);ev.append(('parada',time.time()-t0))
cap.wait();d=open(out,'rb').read();txt=d.decode('utf-16' if d[:2]==b'\xff\xfe' else 'utf-8-sig')
rows=[r for r in csv.DictReader(io.StringIO(txt)) if r['MsBetweenPresents'] not in('NA','')]
key='TimeInMs' if 'TimeInMs' in rows[0] else 'CPUStartTimeInMs'
f=[(float(r[key])/1000,float(r['MsBetweenPresents'])) for r in rows]
near=lambda t:next((n for n,e in ev if (e-0.3<=t<=e+1.5 if n=='arranque' else e-1.0<=t<=e+0.7)),'')
print(len(f),'fotogramas; eventos',[(n,round(t,1)) for n,t in ev])
for n in('','arranque','parada'):
    x=sorted(m for t,m in f if near(t)==n);print(f"{n or 'resto':<9} n={len(x):<5} mediana {x[len(x)//2]:.2f} P99 {x[int(len(x)*.99)]:.2f} máx {x[-1]:.2f} ms; >15 ms: {sum(m>15 for m in x)}")
print('picos:',[(round(t,2),round(m,1),near(t)) for t,m in f if m>15][:25])
