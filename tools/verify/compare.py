"""Compara el motor con fuentes independientes durante unos segundos. Solo lectura.
Uso: python -I compare.py <framelay-cli.exe> <PresentMon.exe> <pid del juego> [segundos]"""
import os,sys,tempfile,subprocess as sp,json,time,ctypes as C,csv,io,statistics as st
motor,pm,pid,secs=os.path.abspath(sys.argv[1]),os.path.abspath(sys.argv[2]),sys.argv[3],int(sys.argv[4]) if len(sys.argv)>4 else 25
NW=0x08000000;ref={};k=C.windll.kernel32
def times():
    a=[C.c_ulonglong() for _ in range(3)];k.GetSystemTimes(*map(C.byref,a));return [x.value for x in a]
# A un archivo: una tubería sin leer se llena y frenaría al motor.
log=tempfile.TemporaryFile()
eng=sp.Popen([motor,'record','--seconds',str(secs),'--pid',pid],stdout=log,creationflags=NW)
time.sleep(2)
n=secs-4;t0=time.time();c0=times()
frames=sp.Popen([pm,'--output_stdout','--no_console_stats','--session_name','framelay-verify','--process_id',pid,'--timed',str(n),'--terminate_after_timed'],stdout=sp.PIPE,stderr=sp.DEVNULL,creationflags=NW)
q='temperature.gpu,power.draw,fan.speed,clocks.gr,clocks.mem,memory.used,utilization.gpu'
g=sp.Popen(['nvidia-smi',f'--query-gpu={q}','--format=csv,noheader,nounits','-lms','500'],stdout=sp.PIPE,text=True,creationflags=NW)
ps=sp.run(['powershell','-NoProfile','-Command',"$o=Get-CimInstance Win32_OperatingSystem;$v=Get-Volume -DriveLetter C;@{ram=($o.TotalVisibleMemorySize-$o.FreePhysicalMemory)*1024;free=$v.SizeRemaining;temps=@(Get-PhysicalDisk|Sort-Object {[int]$_.DeviceId}|Select-Object -Expand FriendlyName)}|ConvertTo-Json"],capture_output=True,text=True,creationflags=NW)
sysref=json.loads(ps.stdout);t_ps=time.time()
data=frames.communicate()[0];raw=data.decode('utf-16' if data[:2]==b'\xff\xfe' or data[1:2]==b'\0' else 'utf-8-sig');t1=time.time();c1=times();g.terminate();smi_rows=[[float(x) for x in l.split(',')] for l in g.communicate()[0].strip().splitlines() if l.count(',')==6 and 'N/A' not in l]
eng.wait();log.seek(0);rec=[json.loads(l) for l in log.read().decode('utf8').splitlines()]
win=[r for r in rec if t0+1<=r['unix']<=t1]
def e(m,rows=win):
    v=[r[m] for r in rows if m in r];return st.mean(v) if v else float('nan')
i,ke,u=[b-a for a,b in zip(c0,c1)];cpu=100*(1-i/(ke+u))
G='pci:01:00.0/';col=lambda j:st.mean(r[j] for r in smi_rows)
rows=[r for r in csv.DictReader(io.StringIO(raw)) if r.get('MsBetweenPresents')]
f=[float(r['MsBetweenPresents']) for r in rows if r['MsBetweenPresents']!='NA' and float(r['MsBetweenPresents'])>0]
s=sorted(f,reverse=True);kk=-(-len(s)//100)
near=min(rec,key=lambda r:abs(r['unix']-t_ps))
T=[('FPS',e('app:target/Performance.FPS'),1000*len(f)/sum(f)),
('FPS 1% low*',win[-1].get('app:target/Performance.FPS.Low1',float('nan')),1000*kk/sum(s[:kk])),
('Uso CPU %',e('cpu:0/CPU.Usage.Total'),cpu),
('GPU temp',e(G+'GPU.Temperature.Core'),col(0)),('GPU W',e(G+'GPU.Power'),col(1)),('GPU vent. %',e(G+'GPU.Fan.0.Percent'),col(2)),
('GPU MHz',e(G+'GPU.Clock.Core'),col(3)),('GPU mem MHz',e(G+'GPU.Clock.Memory'),col(4)),('VRAM MiB',e(G+'GPU.Memory.Used')/2**20,col(5)),('Uso GPU %',e(G+'GPU.Usage.Total'),col(6)),
('GPU % potencia D3DKMT vs NVML',e(G+'GPU.Power.AdapterPercent'),e(G+'GPU.Power.LimitPercent')),
('RAM GiB',near['ram:0/Memory.Used']/2**30,sysref['ram']/2**30),
('Libre C: GB',near.get('disk:0/Storage.Space.Free',float('nan'))/1e9,sysref['free']/1e9)]
print(f'{len(win)} muestras del motor, {len(smi_rows)} de nvidia-smi, {len(f)} fotogramas');print('disco 0:',sysref['temps'][0])
for a,b,c in T:print(f'{a:<32}{b:>12.2f}{c:>12.2f}{(b-c)/c*100 if c else 0:>8.2f} %')
