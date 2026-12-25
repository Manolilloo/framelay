"""Segundos sin tocar teclado ni ratón, y qué hay delante: para no molestar con pruebas que cambian el foco."""
import ctypes as C
class L(C.Structure): _fields_ = [("s", C.c_uint), ("t", C.c_uint)]
l = L(8); C.windll.user32.GetLastInputInfo(C.byref(l)); p = C.c_uint(); C.windll.user32.GetWindowThreadProcessId(C.windll.user32.GetForegroundWindow(), C.byref(p))
print(f"{(C.windll.kernel32.GetTickCount() - l.t) / 1000:.0f} s sin usar; delante, el proceso {p.value}")
