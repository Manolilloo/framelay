// Auxiliar de sensores: el único componente que puede necesitar administrador.
//
// Solo publica lecturas por un pipe local de un único sentido. Nunca lee nada de los clientes,
// así que no se le puede pedir ninguna acción: ni escribir registros ni mover ventiladores.

using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Globalization;
using System.IO;
using System.IO.Pipes;
using System.Linq;
using System.Runtime.InteropServices;
using System.Security.AccessControl;
using System.Security.Principal;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using LibreHardwareMonitor.Hardware;
using LibreHardwareMonitor.PawnIo;
using Microsoft.Win32.SafeHandles;

const int MaxClients = 4;
var idle = TimeSpan.FromSeconds(60);

using var quit = new CancellationTokenSource();
Console.CancelKeyPress += (_, e) => { e.Cancel = true; quit.Cancel(); };

NamedPipeServerStream next;
try
{
    // Falla si el nombre ya existe: ni dos auxiliares ni un impostor que se haya adelantado.
    next = CreatePipe(first: true);
}
catch (Win32Exception)
{
    Console.Error.WriteLine("Ya hay otro auxiliar en marcha.");
    return 3;
}

var access = DriverAccess.Check();
using var sensors = access == "ok" ? new Sensors() : null;
var clients = new List<NamedPipeServerStream>();
var lastClient = DateTime.UtcNow;
byte[] hello = [];
try
{
    var accept = next.WaitForConnectionAsync(quit.Token);
    var due = DateTime.UtcNow;
    while (true)
    {
        // Al ritmo de un segundo, tarde lo que tarde la lectura.
        due = new[] { due.AddSeconds(1), DateTime.UtcNow }.Max();
        var tick = Task.Delay(due - DateTime.UtcNow is var d && d > TimeSpan.Zero ? d : TimeSpan.Zero, quit.Token);
        // Entre lecturas se atienden las conexiones nuevas.
        while (await Task.WhenAny(accept, tick) == accept)
        {
            await accept;
            if (clients.Count == 0)
            {
                sensors?.Refresh();
                hello = Hello(access, sensors);
            }
            if (await Send(next, hello, quit.Token)) clients.Add(next);
            next = await NextPipe(clients, quit.Token);
            accept = next.WaitForConnectionAsync(quit.Token);
        }
        await tick;

        if (clients.Count > 0)
        {
            lastClient = DateTime.UtcNow;
            var message = Encoding.UTF8.GetBytes("{\"values\":[]}\n");
            if (sensors is not null)
            {
                // Si aparecen o desaparecen sensores se vuelve a enviar la lista completa.
                if (sensors.Refresh()) message = hello = Hello(access, sensors);
                else message = Encoding.UTF8.GetBytes("{\"values\":[" + sensors.Values() + "]}\n");
            }
            foreach (var c in clients.ToArray())
            {
                if (await Send(c, message, quit.Token)) continue;
                clients.Remove(c);
                c.Dispose();
            }
        }
        else if (DateTime.UtcNow - lastClient > idle)
        {
            return 0; // Nadie lo usa: no se deja un proceso elevado abierto.
        }
    }
}
catch (OperationCanceledException)
{
    return 0;
}
finally
{
    clients.ForEach(c => c.Dispose());
    next.Dispose();
}

static NamedPipeServerStream CreatePipe(bool first)
{
    var acl = new PipeSecurity();
    void Allow(IdentityReference who, PipeAccessRights rights) =>
        acl.AddAccessRule(new PipeAccessRule(who, rights, AccessControlType.Allow));
    using var me = WindowsIdentity.GetCurrent();
    // El propietario es «Administradores» cuando está elevado: así lo reconoce el motor.
    Allow(me.Owner!, PipeAccessRights.FullControl);
    Allow(new SecurityIdentifier(WellKnownSidType.LocalSystemSid, null), PipeAccessRights.FullControl);
    Allow(new SecurityIdentifier(WellKnownSidType.InteractiveSid, null), PipeAccessRights.Read);
    acl.AddAccessRule(new PipeAccessRule(new SecurityIdentifier(WellKnownSidType.NetworkSid, null),
        PipeAccessRights.FullControl, AccessControlType.Deny));
    return new NamedPipeServerStream(PipeDirection.Out, true, false, Native.CreatePipe(acl.GetSecurityDescriptorBinaryForm(), first, MaxClients + 1));
}

// Con todas las plazas ocupadas se cierra la conexión más antigua.
static async Task<NamedPipeServerStream> NextPipe(List<NamedPipeServerStream> clients, CancellationToken quit)
{
    while (clients.Count >= MaxClients)
    {
        clients[0].Dispose();
        clients.RemoveAt(0);
        await Task.Yield();
        quit.ThrowIfCancellationRequested();
    }
    return CreatePipe(first: false);
}

// Un cliente que no lee no puede detener al resto.
static async Task<bool> Send(NamedPipeServerStream c, byte[] data, CancellationToken quit)
{
    using var limit = CancellationTokenSource.CreateLinkedTokenSource(quit);
    limit.CancelAfter(TimeSpan.FromSeconds(1));
    try
    {
        await c.WriteAsync(data, 0, data.Length, limit.Token);
        return true;
    }
    catch (Exception e) when (e is IOException or OperationCanceledException or ObjectDisposedException)
    {
        quit.ThrowIfCancellationRequested();
        return false;
    }
}

static byte[] Hello(string access, Sensors? s)
{
    using var me = WindowsIdentity.GetCurrent();
    var admin = new WindowsPrincipal(me).IsInRole(WindowsBuiltInRole.Administrator) ? "true" : "false";
    var pawnio = PawnIo.Version is { } v ? Json.Text(v.ToString()) : "null";
    return Encoding.UTF8.GetBytes(
        $"{{\"protocol\":1,\"access\":{Json.Text(access)},\"pawnio\":{pawnio},\"admin\":{admin},\"sensors\":[{s?.Describe()}]}}\n");
}

static class Json
{
    public static string Text(string s)
    {
        var b = new StringBuilder("\"");
        foreach (var c in s)
        {
            if (c is '"' or '\\') b.Append('\\').Append(c);
            else if (c < ' ') b.Append("\\u").Append(((int)c).ToString("x4"));
            else b.Append(c);
        }
        return b.Append('"').ToString();
    }

    /// Un valor que no es un número no se envía como si lo fuera.
    public static string Number(float? v) =>
        v is { } n && !float.IsNaN(n) && !float.IsInfinity(n) ? n.ToString("R", CultureInfo.InvariantCulture) : "null";
}

static class Native
{
    [StructLayout(LayoutKind.Sequential)]
    private struct Security
    {
        public int Size;
        public nint Descriptor;
        public int Inherit;
    }

    [DllImport("kernel32", EntryPoint = "CreateNamedPipeW", CharSet = CharSet.Unicode, SetLastError = true)]
    [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    private static extern SafePipeHandle CreateNamedPipe(string name, uint open, uint mode, int max, int output, int input, int timeout, ref Security security);

    /// Windows deja pedir que el nombre sea nuevo y que nadie entre por la red; .NET Framework, no.
    public static SafePipeHandle CreatePipe(byte[] descriptor, bool first, int max)
    {
        const uint outbound = 2, overlapped = 0x40000000, firstInstance = 0x80000, rejectRemote = 8;
        var pin = GCHandle.Alloc(descriptor, GCHandleType.Pinned);
        try
        {
            var s = new Security { Size = Marshal.SizeOf<Security>(), Descriptor = pin.AddrOfPinnedObject() };
            var h = CreateNamedPipe(@"\\.\pipe\framelay-sensors", outbound | overlapped | (first ? firstInstance : 0), rejectRemote, max, 1 << 16, 0, 0, ref s);
            return h.IsInvalid ? throw new Win32Exception() : h;
        }
        finally
        {
            pin.Free();
        }
    }
}

/// Sin el driver, LibreHardwareMonitor no da error: devuelve 0 °C, 0 W y 1,55 V.
/// Por eso se comprueba antes y, si no responde, no se lee ni se publica nada.
static class DriverAccess
{
    [DllImport("kernel32", EntryPoint = "CreateFileW", CharSet = CharSet.Unicode, SetLastError = true)]
    [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    private static extern SafeFileHandle CreateFile(string name, uint access, uint share, nint security, uint mode, uint flags, nint template);

    public static string Check()
    {
#if FRAMELAY_TEST_WITHOUT_DRIVER
        return "ok"; // Solo para comprobar que el motor descarta esos valores falsos.
#else
        if (!PawnIo.IsInstalled) return "missing";
        const uint readWrite = 0xC0000000, share = 3, openExisting = 3;
        const int accessDenied = 5;
        using var h = CreateFile(@"\\?\GLOBALROOT\Device\PawnIO", readWrite, share, 0, openExisting, 0, 0);
        if (!h.IsInvalid) return "ok";
        return Marshal.GetLastWin32Error() == accessDenied ? "denied" : "not_running";
#endif
    }
}

/// CPU y placa. Lo demás ya lo lee el motor sin privilegios. Los controladores USB y los módulos
/// de memoria quedan fuera: consultarlos puede interferir con el software de iluminación.
sealed class Sensors : IDisposable
{
    private readonly Computer _computer = new() { IsCpuEnabled = true, IsMotherboardEnabled = true };
    private List<(IHardware Hardware, ISensor Sensor)> _list = [];

    public Sensors()
    {
        _computer.Open();
        // Algunos valores solo existen a partir de la segunda lectura.
        Refresh();
    }

    /// Lee todo. Devuelve `true` si la lista de sensores ha cambiado.
    public bool Refresh()
    {
        var now = new List<(IHardware, ISensor)>();
        foreach (var top in _computer.Hardware)
        {
            foreach (var h in top.SubHardware.Prepend(top))
            {
                h.Update();
                now.AddRange(h.Sensors.Where(Useful).Select(s => (h, s)));
            }
        }
        var changed = !now.Select(x => x.Item2.Identifier).SequenceEqual(_list.Select(x => x.Sensor.Identifier));
        _list = now;
        return changed;
    }

    private static bool Useful(ISensor s) =>
        s.SensorType is SensorType.Temperature or SensorType.Fan or SensorType.Control or SensorType.Voltage or SensorType.Power;

    public string Describe() => string.Join(",", _list.Select(x =>
        $"{{\"hardware\":{Json.Text(x.Hardware.HardwareType.ToString())},\"id\":{Json.Text(x.Sensor.Identifier.ToString())},\"type\":{Json.Text(x.Sensor.SensorType.ToString())},\"name\":{Json.Text(x.Sensor.Name)}}}"));

    public string Values() => string.Join(",", _list.Select(x => Json.Number(x.Sensor.Value)));

    public void Dispose() => _computer.Close();
}
