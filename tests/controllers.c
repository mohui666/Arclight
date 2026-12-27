/* Capture slot presence from the system XInput DLLs of this Wine prefix.
 * Only read connection status. No input values, IDs or device names leave it. */
#define WIN32_LEAN_AND_MEAN
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <xinput.h>
#include <stdio.h>

static int slots(const char *name)
{
    HMODULE library = LoadLibraryExA(name, NULL, LOAD_LIBRARY_SEARCH_SYSTEM32);
    union { FARPROC proc; DWORD (WINAPI *get)(DWORD, XINPUT_STATE *); } state;
    unsigned int connected = 0;
    if (!library) return -1;
    state.proc = GetProcAddress(library, "XInputGetState");
    if (!state.proc) return -1;
    for (DWORD i = 0; i < XUSER_MAX_COUNT; ++i)
    {
        XINPUT_STATE sample = {0};
        DWORD result = state.get(i, &sample);
        if (result == ERROR_SUCCESS) connected |= 1u << i;
        else if (result != ERROR_DEVICE_NOT_CONNECTED) return -1;
    }
    return (int)connected;
}
int main(void)
{
    int modern = slots("xinput1_4.dll");
    int legacy = slots("xinput1_3.dll");
    printf("Controllers: %u %d %d\n", (unsigned)sizeof(void *) * 8, modern, legacy);
    fflush(stdout);
    return 0;
}
