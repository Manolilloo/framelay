"""Consumo de la ventana en cada situación (~45 s). Uso: python -I ui_uso.py <carpeta con los .exe> [--software]"""
import ctypes as C, os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); sys.dont_write_bytecode = True
import ui_app as A
from h7 import K, U
from ctypes import wintypes as W
K.OpenProcess.restype = W.HANDLE; K.GetProcessTimes.argtypes = [W.HANDLE] + [C.c_void_p] * 4; K.QueryProcessCycleTime.argtypes = K.QueryThreadCycleTime.argtypes = [W.HANDLE, C.c_void_p]; K.K32GetProcessMemoryInfo.argtypes = [W.HANDLE, C.c_void_p, W.DWORD]


class Mem(C.Structure): _fields_ = [("cb", W.DWORD), ("faults", W.DWORD)] + [(n, C.c_size_t) for n in ("peak_ws", "ws", "a", "b", "c", "d", "pagefile", "peak_pf", "private")]


def cpu(h):
    """Segundos de procesador, por ciclos: el reloj normal de Windows no ve los trabajos muy cortos."""
    n = C.c_uint64(); K.QueryProcessCycleTime(h, C.byref(n)); return n.value / HZ


def hertz():
    """Ciclos por segundo de un hilo ocupado."""
    K.GetCurrentThread.restype = W.HANDLE; a, b = C.c_uint64(), C.c_uint64(); t = K.GetCurrentThread(); e = time.perf_counter() + .3; K.QueryThreadCycleTime(t, C.byref(a))
    while time.perf_counter() < e: pass
    K.QueryThreadCycleTime(t, C.byref(b)); return (b.value - a.value) / .3


def gpu(pid):
    q = f"(Get-Counter '\\GPU Engine(pid_{pid}_*engtype_3D)\\Utilization Percentage' -SampleInterval 3 -EA SilentlyContinue).CounterSamples | Measure-Object CookedValue -Sum | % Sum"
    r = A.sp.run(["powershell", "-NoProfile", "-Command", q], capture_output=True, text=True, creationflags=A.NW).stdout.strip(); print(f"{'':28} GPU {r or '0'} %")


def use(name, pid, s=6):
    h = K.OpenProcess(0x1000, False, pid); a, t = cpu(h), time.perf_counter(); time.sleep(s); d = (cpu(h) - a) / (time.perf_counter() - t) * 100
    m = Mem(cb=C.sizeof(Mem)); K.K32GetProcessMemoryInfo(h, C.byref(m), m.cb)
    print(f"{name:28} CPU {d:5.2f} % de un núcleo ({d / os.cpu_count():.3f} % del total)   RAM privada {m.private / 2**20:5.1f} MB   en uso {m.ws / 2**20:5.1f} MB", flush=True)


if __name__ == "__main__":
    HZ = hertz()
    with A.Run() as r:
        p = r.app.pid; time.sleep(5); use("Inicio, gráfica en marcha", p, 5); gpu(p)
        A.click(38, 102); time.sleep(1.5); use("Overlay, quieta", p, 4); A.click(38, 214); time.sleep(1); use("Ajustes, quieta", p, 4)
        U.ShowWindow(A.app(), 7); time.sleep(1); use("Minimizada", p, 4); use("Motor", r.p[-2].pid, 5)
