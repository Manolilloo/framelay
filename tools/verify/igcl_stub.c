/* DLL simulada de Intel IGCL, compilada con la cabecera oficial. SOLO PRUEBAS.
   Comprueba que las estructuras escritas en Rust coinciden con las de Intel. */
#include <stdio.h>
#include <stdbool.h>
#include <stddef.h>
#include <string.h>
#include <windows.h>
#define ctlInit header_ctlInit
#include "igcl_api.h"
#undef ctlInit
#define P(n, v) printf("%s=%zu ", n, (size_t)(v))
#define T ctl_power_telemetry_t
#ifdef LAYOUT
int main(void) {
    P("init", sizeof(ctl_init_args_t)); P("init.flags", offsetof(ctl_init_args_t, flags));
    P("properties", sizeof(ctl_device_adapter_properties_t)); P("properties.driver", offsetof(ctl_device_adapter_properties_t, driver_version));
    P("properties.name", offsetof(ctl_device_adapter_properties_t, name)); P("properties.bdf", offsetof(ctl_device_adapter_properties_t, adapter_bdf));
    P("telemetry", sizeof(T)); P("telemetry.limited", offsetof(T, gpuPowerLimited)); P("telemetry.vram_temperature", offsetof(T, vramCurrentTemperature));
    P("telemetry.card", offsetof(T, totalCardEnergyCounter)); P("telemetry.fans", offsetof(T, fanSpeed));
    P("memory", sizeof(ctl_mem_state_t)); P("memory.total", offsetof(ctl_mem_state_t, size));
    return 0;
}
#else
#define X __declspec(dllexport)
static int reads;
static ctl_oc_telemetry_item_t d(ctl_units_t u, double v) { ctl_oc_telemetry_item_t i; memset(&i, 0, sizeof i); i.bSupported = 1; i.units = u; i.type = CTL_DATA_TYPE_DOUBLE; i.value.datadouble = v; return i; }
static ctl_oc_telemetry_item_t n(ctl_units_t u, uint32_t v) { ctl_oc_telemetry_item_t i = d(u, 0); i.type = CTL_DATA_TYPE_UINT32; i.value.datau32 = v; return i; }
X ctl_result_t ctlInit(ctl_init_args_t *a, ctl_api_handle_t *h) { if (a->Size != sizeof *a) return CTL_RESULT_ERROR_INVALID_SIZE; *h = (ctl_api_handle_t)1; reads = 0; return CTL_RESULT_SUCCESS; }
X ctl_result_t stub_close(ctl_api_handle_t h) { return h == (ctl_api_handle_t)1 ? CTL_RESULT_SUCCESS : CTL_RESULT_ERROR_INVALID_ARGUMENT; }
X ctl_result_t stub_devices(ctl_api_handle_t h, uint32_t *c, ctl_device_adapter_handle_t *o) { if (*c) o[0] = (ctl_device_adapter_handle_t)2; *c = 1; return CTL_RESULT_SUCCESS; }
X ctl_result_t stub_properties(ctl_device_adapter_handle_t h, ctl_device_adapter_properties_t *p) {
    LUID l = {7, 1};
    if (p->Size != sizeof *p || p->device_id_size != sizeof l) return CTL_RESULT_ERROR_INVALID_SIZE;
    memcpy(p->pDeviceID, &l, sizeof l); p->device_type = CTL_DEVICE_TYPE_GRAPHICS; p->pci_vendor_id = 0x8086; return CTL_RESULT_SUCCESS; }
X ctl_result_t stub_telemetry(ctl_device_adapter_handle_t h, T *t) {
    if (t->Size != sizeof *t) return CTL_RESULT_ERROR_INVALID_SIZE;
    if (t->Version > 0) return CTL_RESULT_ERROR_UNSUPPORTED_VERSION; /* driver antiguo: obliga a repetir con la 0 */
    t->timeStamp = d(CTL_UNITS_TIME_SECONDS, 100.0 + reads); t->gpuEnergyCounter = d(CTL_UNITS_ENERGY_JOULES, 5000.0 + 100 * reads);
    t->totalCardEnergyCounter = d(CTL_UNITS_ENERGY_JOULES, 9000.0 + 150 * reads); t->globalActivityCounter = d(CTL_UNITS_TIME_SECONDS, 10 + .5 * reads);
    t->gpuVoltage = d(CTL_UNITS_VOLTAGE_VOLTS, .9); t->gpuCurrentClockFrequency = n(CTL_UNITS_FREQUENCY_MHZ, 2400); t->gpuCurrentTemperature = n(CTL_UNITS_TEMPERATURE_CELSIUS, 61);
    t->gpuPowerLimited = 1; t->fanSpeed[1] = n(CTL_UNITS_ANGULAR_SPEED_RPM, 1200); reads++; return CTL_RESULT_SUCCESS; }
X ctl_result_t stub_modules(ctl_device_adapter_handle_t h, uint32_t *c, ctl_mem_handle_t *o) { if (*c && o) o[0] = (ctl_mem_handle_t)3; *c = 1; return CTL_RESULT_SUCCESS; }
X ctl_result_t stub_memory(ctl_mem_handle_t h, ctl_mem_state_t *s) { if (s->Size != sizeof *s) return CTL_RESULT_ERROR_INVALID_SIZE; s->free = 9000000000ull; s->size = 12000000000ull; return CTL_RESULT_SUCCESS; }
#endif
