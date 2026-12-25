import ctypes as C,time
u=C.c_uint;n=C.WinDLL(r'C:\Windows\System32\nvml.dll')
n.nvmlErrorString.restype=C.c_char_p
def call(name,*a):
    try:f=getattr(n,name)
    except AttributeError:return 'NO EXPORT',0
    t=time.perf_counter();r=f(*a);return ('OK' if r==0 else n.nvmlErrorString(r).decode()),(time.perf_counter()-t)*1e3
print('init',call('nvmlInit_v2'));h=C.c_void_p();call('nvmlDeviceGetHandleByIndex_v2',u(0),C.byref(h))
def one(name,*pre):
    v=u();r,t=call(name,h,*pre,C.byref(v));print(f'{name}{[p.value for p in pre]}: {v.value if r=="OK" else r}  {t:.3f}ms')
for _ in range(2):
    one('nvmlDeviceGetTemperature',u(0));one('nvmlDeviceGetPowerUsage');one('nvmlDeviceGetEnforcedPowerLimit')
for i in range(4): one('nvmlDeviceGetClockInfo',u(i))
one('nvmlDeviceGetNumFans');one('nvmlDeviceGetFanSpeed_v2',u(0))
class F(C.Structure):_fields_=[('v',u),('fan',u),('s',u)]
for i in range(3):
    f=F(C.sizeof(F)|1<<24,i,0);print('FanRPM',i,call('nvmlDeviceGetFanSpeedRPM',h,C.byref(f)),f.s)
class M(C.Structure):_fields_=[('v',u),('m',C.c_int)]
m=M(8|1<<24,0);print('Margin',call('nvmlDeviceGetMarginTemperature',h,C.byref(m)),m.m)
class U(C.Structure):_fields_=[('g',u),('m',u)]
x=U();print('Util',call('nvmlDeviceGetUtilizationRates',h,C.byref(x)),x.g,x.m)
class Me(C.Structure):_fields_=[('t',C.c_ulonglong),('f',C.c_ulonglong),('u',C.c_ulonglong)]
x=Me();print('Mem',call('nvmlDeviceGetMemoryInfo',h,C.byref(x)),x.t>>20,x.f>>20,x.u>>20)
for k in('Encoder','Decoder'):
    a,b=u(),u();print(k,call(f'nvmlDeviceGet{k}Utilization',h,C.byref(a),C.byref(b)),a.value,b.value)
q=C.c_ulonglong();print('Throttle',call('nvmlDeviceGetCurrentClocksEventReasons',h,C.byref(q)),hex(q.value))
class FV(C.Structure):_fields_=[('id',u),('sc',u),('ts',C.c_longlong),('lat',C.c_longlong),('vt',u),('ret',u),('val',C.c_ulonglong)]
fv=FV(82,0);print('MemTemp field',call('nvmlDeviceGetFieldValues',h,1,C.byref(fv)),'ret',n.nvmlErrorString(fv.ret).decode(),fv.val)
# NvAPI (consultas NO documentadas, las que usa LibreHardwareMonitor) solo lectura
nv=C.WinDLL(r'C:\Windows\System32\nvapi64.dll');Q=nv.nvapi_QueryInterface;Q.restype=C.c_void_p;Q.argtypes=[u]
def g(i,*t):
    p=Q(i);return C.CFUNCTYPE(C.c_int,*t)(p) if p else None
print('nvapi init',g(0x0150E828)());hs=(C.c_void_p*64)();c=C.c_int();g(0xE5AC921F,C.c_void_p,C.c_void_p)(hs,C.byref(c));H=hs[0]
class T(C.Structure):_fields_=[('v',u),('mask',u),('r',C.c_int*8),('t',C.c_int*32)]
f=g(0x65FE3AAD,C.c_void_p,C.c_void_p)
if f:
    for bit in range(12):
        t=T(C.sizeof(T)|2<<16,1<<bit);r=f(H,C.byref(t));print('nvapi thermal bit',bit,'ret',r,[(i,x/256) for i,x in enumerate(t.t) if x][:12])
class V(C.Structure):_fields_=[('v',u),('fl',u),('p',u*8),('uv',u),('p2',u*8)]
f=g(0x465F9BCF,C.c_void_p,C.c_void_p);v=V(C.sizeof(V)|1<<16);print('nvapi voltaje',f(H,C.byref(v)) if f else 'no',v.uv/1e6)
n.nvmlShutdown()
