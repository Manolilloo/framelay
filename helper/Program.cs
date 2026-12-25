// Auxiliar de sensores: el único componente que puede necesitar administrador.
//
// Solo publica lecturas por un pipe local de un único sentido. Nunca lee nada de los clientes,
// así que no se le puede pedir ninguna acción: ni escribir registros ni mover ventiladores.

using System.IO.Pipes;
using System.Runtime.InteropServices;
using System.Security.AccessControl;
using System.Security.Principal;
using System.Text;
using System.Text.Json;
using LibreHardwareMonitor.Hardware;
using LibreHardwareMonitor.PawnIo;
using Microsoft.Win32.SafeHandles;

const string PipeName = "framelay-sensors";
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
catch (Exception e) when (e is UnauthorizedAccessException or IOException)
{
    Console.Error.WriteLine("Ya hay otro auxiliar en marcha.");
    return 3;
}

var access = DriverAccess.Check();
using var sensors = access.Ok ? new Sensors() : null;
var clients = new List<NamedPipeServerStream>();
var lastClient = DateTime.UtcNow;
byte[] hello = [];
try
{
    var accept = next.WaitForConnectionAsync(quit.Token);
    using var timer = new PeriodicTimer(TimeSpan.FromSeconds(1));
    while (true)
    {
        var tick = timer.WaitForNextTickAsync(quit.Token).AsTask();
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
                else message = JsonSerializer.SerializeToUtf8Bytes(new { values = sensors.Values() }).Append((byte)'\n').ToArray();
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
    // El propietario es «Administradores» cuando está elevado.
    Allow(me.Owner!, PipeAccessRights.FullControl);
    Allow(new SecurityIdentifier(WellKnownSidType.LocalSystemSid, null), PipeAccessRights.FullControl);
    Allow(new SecurityIdentifier(WellKnownSidType.InteractiveSid, null), PipeAccessRights.Read);
    acl.AddAccessRule(new PipeAccessRule(new SecurityIdentifier(WellKnownSidType.NetworkSid, null),
        PipeAccessRights.FullControl, AccessControlType.Deny));
    var options = PipeOptions.Asynchronous | (first ? PipeOptions.FirstPipeInstance : 0);
    return NamedPipeServerStreamAcl.Create(PipeName, PipeDirection.Out, MaxClients + 1, PipeTransmissionMode.Byte,
        options, 0, 1 << 16, acl);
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
        await c.WriteAsync(data, limit.Token);
        return true;
    }
    catch (Exception e) when (e is IOException or OperationCanceledException or ObjectDisposedException)
    {
        quit.ThrowIfCancellationRequested();
        return false;
    }
}

static byte[] Hello(DriverAccess access, Sensors? s) =>
    JsonSerializer.SerializeToUtf8Bytes(new
    {
        protocol = 1,
        access = access.State,
        pawnio = PawnIo.Version?.ToString(),
        admin = Environment.IsPrivilegedProcess,
        sensors = s?.Describe() ?? [],
    }).Append((byte)'\n').ToArray();

/// Sin el driver, LibreHardwareMonitor no da error: devuelve 0 °C, 0 W y 1,55 V.
/// Por eso se comprueba antes y, si no responde, no se lee ni se publica nada.
sealed record DriverAccess(string State)
{
    public bool Ok => State == "ok";

    [DllImport("kernel32", EntryPoint = "CreateFileW", CharSet = CharSet.Unicode, SetLastError = true)]
    [DefaultDllImportSearchPaths(DllImportSearchPath.System32)]
    private static extern SafeFileHandle CreateFile(string name, uint access, uint share, nint security, uint mode, uint flags, nint template);

    public static DriverAccess Check()
    {
#if FRAMELAY_TEST_WITHOUT_DRIVER
        return new("ok"); // Solo para comprobar que el motor descarta esos valores falsos.
#else
        if (!PawnIo.IsInstalled) return new("missing");
        const uint readWrite = 0xC0000000, share = 3, openExisting = 3;
        const int accessDenied = 5;
        using var h = CreateFile(@"\\?\GLOBALROOT\Device\PawnIO", readWrite, share, 0, openExisting, 0, 0);
        if (!h.IsInvalid) return new("ok");
        return new(Marshal.GetLastPInvokeError() == accessDenied ? "denied" : "not_running");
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

    public object[] Describe() => _list.Select(x => (object)new
    {
        hardware = x.Hardware.HardwareType.ToString(),
        id = x.Sensor.Identifier.ToString(),
        type = x.Sensor.SensorType.ToString(),
        name = x.Sensor.Name,
    }).ToArray();

    public float?[] Values() => _list.Select(x => x.Sensor.Value is { } v && float.IsFinite(v) ? v : (float?)null).ToArray();

    public void Dispose() => _computer.Close();
}
