import ctypes as C,time,struct
from ctypes import wintypes as W
u=C.c_uint32;q=C.c_uint64
g=C.WinDLL('gdi32')
class AI(C.Structure):_fields_=[('h',u),('luid',C.c_int32*2),('src',u),('pr',u)]
class EN(C.Structure):_fields_=[('n',u),('p',C.c_void_p)]
class QA(C.Structure):_fields_=[('h',u),('t',C.c_int),('p',C.c_void_p),('s',u)]
class PD(C.Structure):_fields_=[('i',u),('mf',q),('mmf',q),('mmoc',q),('bw',q),('pcie',q),('fan',u),('pw',u),('temp',u),('ov',C.c_ubyte)]
e=EN(0,None);g.D3DKMTEnumAdapters2(C.byref(e));a=(AI*e.n)();e.p=C.addressof(a);g.D3DKMTEnumAdapters2(C.byref(e))
for x in a[:e.n]:
    b=C.create_unicode_buffer(1040);r=g.D3DKMTQueryAdapterInfo(C.byref(QA(x.h,8,C.addressof(b),2080)))
    p=PD();t=time.perf_counter();r=g.D3DKMTQueryAdapterInfo(C.byref(QA(x.h,62,C.addressof(p),C.sizeof(p))));d=(time.perf_counter()-t)*1e3
    print('D3DKMT',b.value,'ret',hex(r&0xffffffff),'temp',p.temp/10,'fan',p.fan,'power%',p.pw/10,'mem MHz',p.mf/1e6,f'{d:.3f}ms');g.D3DKMTCloseAdapter(C.byref(u(x.h)))
k=C.WinDLL('kernel32',use_last_error=True);k.CreateFileW.restype=C.c_void_p;k.CreateFileW.argtypes=[W.LPCWSTR,u,u,C.c_void_p,u,u,C.c_void_p]
k.DeviceIoControl.argtypes=[C.c_void_p,u,C.c_void_p,u,C.c_void_p,u,C.c_void_p,C.c_void_p];k.CloseHandle.argtypes=[C.c_void_p]
for i in range(3):
    h=k.CreateFileW(fr'\\.\PhysicalDrive{i}',0,3,None,3,0,None)
    if h in(None,2**64-1):print('disk',i,'open err',C.get_last_error());continue
    def io(inp,n):
        o=C.create_string_buffer(n);bi=C.create_string_buffer(inp,max(len(inp),n));r=u();t=time.perf_counter()
        ok=k.DeviceIoControl(h,0x2D1400,bi,len(bi),o,n,C.byref(r),None);return ok,C.get_last_error(),o.raw[:r.value],(time.perf_counter()-t)*1e3
    ok,er,o,d=io(struct.pack('<IIQ',52,0,0),512)
    print('disk',i,'TemperatureProperty',ok,er if not ok else [struct.unpack_from('<Hh',o,24+16*j) for j in range(struct.unpack_from('<H',o,12)[0])],f'{d:.2f}ms')
    ok,er,o,d=io(struct.pack('<II10I',50,0,3,2,2,0,40,512,0,0,0,0),8+40+512)
    if ok and len(o)>=560:
        s=o[48:];print('   NVMe SMART: crit',s[0],'temp C',struct.unpack_from('<H',s,1)[0]-273,'desgaste %',s[5],f'{d:.2f}ms')
    else:print('   NVMe SMART',ok,er,len(o))
    k.CloseHandle(h)
P=C.WinDLL('pdh');Qh=C.c_void_p();P.PdhOpenQueryW(None,0,C.byref(Qh))
paths=[r'\Processor Information(_Total)\% Processor Performance',r'\Processor Information(_Total)\% Processor Utility',r'\Processor Information(_Total)\% Performance Limit',r'\Processor Information(_Total)\Performance Limit Flags',r'\Processor Information(0,*)\% Processor Performance',r'\Thermal Zone Information(*)\High Precision Temperature',r'\Energy Meter(*)\Power',r'\GPU Engine(*)\Utilization Percentage',r'\GPU Adapter Memory(*)\Dedicated Usage',r'\PhysicalDisk(*)\% Idle Time',r'\PhysicalDisk(*)\Avg. Disk sec/Transfer']
cs=[]
for p in paths:
    c=C.c_void_p();r=P.PdhAddEnglishCounterW(Qh,p,None,C.byref(c));cs.append(c if r==0 else None)
    if r:print('PDH add',p,hex(r&0xffffffff))
P.PdhCollectQueryData(Qh);time.sleep(1);t=time.perf_counter();P.PdhCollectQueryData(Qh);print(f'PDH collect {(time.perf_counter()-t)*1e3:.2f}ms')
class IT(C.Structure):_fields_=[('name',C.c_wchar_p),('st',u),('v',C.c_double)]
for p,c in zip(paths,cs):
    if not c:continue
    s,n=u(0),u(0);P.PdhGetFormattedCounterArrayW(c,0x200,C.byref(s),C.byref(n),None)
    b=C.create_string_buffer(max(s.value,8));r=P.PdhGetFormattedCounterArrayW(c,0x200,C.byref(s),C.byref(n),b)
    it=C.cast(b,C.POINTER(IT));v=[(it[j].name[-28:],round(it[j].v,3)) for j in range(n.value)] if r==0 else []
    v.sort(key=lambda z:-z[1]);print(p,hex(r&0xffffffff),'inst',n.value,v[:5])
P.PdhCloseQuery(Qh)
U=C.WinDLL('user32',use_last_error=True);m=0x4000|7
r1=U.RegisterHotKey(None,1,m,0x86);r2=U.RegisterHotKey(None,2,m,0x86);print('hotkey',r1,'duplicada',r2,'err',C.get_last_error());U.UnregisterHotKey(None,1)
A=C.WinDLL(r'C:\Windows\System32\amdadlx64.dll');v=q();print('ADLX',A.ADLXQueryFullVersion(C.byref(v)),hex(v.value))
O=k.OpenFileMappingW;O.restype=C.c_void_p
for nme in('Global\\HWiNFO_SENS_SM2','RTSSSharedMemoryV2','MAHMSharedMemory'):print(nme,'presente' if O(4,0,nme) else 'ausente')
