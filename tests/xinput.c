/* Validate the real Wine builtin DLLs through the Windows loader. No virtual
 * controller or vibration is created. A connected device is optional. */
#define WIN32_LEAN_AND_MEAN
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <xinput.h>
#include <stdio.h>
#include <string.h>

#define CHECK(e) do { if (!(e)) { fprintf(stderr, "%s:%d: %s failed (%lu)\n", name, __LINE__, #e, GetLastError()); return 1; } } while (0)
static int verify(const char *name)
{
    HMODULE module = LoadLibraryExA(name, NULL, LOAD_LIBRARY_SEARCH_SYSTEM32);
    XINPUT_STATE state;
    XINPUT_CAPABILITIES caps;
    DWORD code, present = 0;
    union { FARPROC address; DWORD (WINAPI *call)(DWORD, XINPUT_STATE *); } read_state;
    union { FARPROC address; DWORD (WINAPI *call)(DWORD, DWORD, XINPUT_CAPABILITIES *); } capabilities;
    union { FARPROC address; DWORD (WINAPI *call)(DWORD, DWORD, XINPUT_KEYSTROKE *); } keys;
    CHECK(module);
    read_state.address = GetProcAddress(module, "XInputGetState");
    capabilities.address = GetProcAddress(module, "XInputGetCapabilities");
    keys.address = GetProcAddress(module, "XInputGetKeystroke");
    CHECK(read_state.address && capabilities.address);
    CHECK(GetProcAddress(module, "XInputSetState"));
    if (!strcmp(name, "xinput1_3.dll") || !strcmp(name, "xinput1_4.dll"))
    {
        CHECK(GetProcAddress(module, MAKEINTRESOURCEA(2)) == read_state.address);
        CHECK(GetProcAddress(module, MAKEINTRESOURCEA(100)) == GetProcAddress(module, "XInputGetStateEx"));
        CHECK(GetProcAddress(module, MAKEINTRESOURCEA(100)) != NULL);
        CHECK(GetProcAddress(module, MAKEINTRESOURCEA(8)) == keys.address && keys.address);
        if (!strcmp(name, "xinput1_4.dll")) CHECK(GetProcAddress(module, MAKEINTRESOURCEA(108)));
    }
    CHECK(read_state.call(0, NULL) == ERROR_BAD_ARGUMENTS);
    CHECK(read_state.call(4, &state) == ERROR_BAD_ARGUMENTS);
    CHECK(capabilities.call(4, 0, &caps) == ERROR_BAD_ARGUMENTS);
    if (keys.address)
    {
        XINPUT_KEYSTROKE key;
        CHECK(keys.call(4, 0, &key) == ERROR_BAD_ARGUMENTS);
        code = keys.call(0xff, 0, &key);
        CHECK(code == ERROR_EMPTY || code == ERROR_SUCCESS);
    }
    for (DWORD user = 0; user < 4; user++)
    {
        code = read_state.call(user, &state);
        CHECK(code == ERROR_SUCCESS || code == ERROR_DEVICE_NOT_CONNECTED);
        if (code == ERROR_SUCCESS)
        {
            CHECK(state.dwPacketNumber);
            ++present;
        }
        code = capabilities.call(user, 0, &caps);
        CHECK(code == ERROR_SUCCESS || code == ERROR_DEVICE_NOT_CONNECTED);
    }
    printf("XInput %u-bit %s: %lu connected, 0 failures\n", 8u * (unsigned)sizeof(void *), name, present);
    return 0;
}
int main(void)
{
    static const char *names[] = {"xinput1_1.dll","xinput1_2.dll","xinput1_3.dll",
                                 "xinput1_4.dll","xinputuap.dll","xinput9_1_0.dll"};
    for (unsigned i = 0; i < sizeof(names)/sizeof(names[0]); ++i)
        if (verify(names[i])) return 1;
    return 0;
}
