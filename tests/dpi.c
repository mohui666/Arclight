/* SPDX-License-Identifier: LGPL-2.1-or-later
 * A process with a different DPI awareness queries a hidden window over the
 * server boundary. Reading our own HWND would use the local win32u fast path. */
#define WIN32_LEAN_AND_MEAN
#define UNICODE
#include <windows.h>
#include <stdio.h>
#include <stdint.h>
#include <stdlib.h>

static int read_remote(HWND window, int scale)
{
    RECT rect;
    POINT pt = {0};
    if (scale == 2 && !SetProcessDPIAware()) return 2;
    if (!GetWindowRect(window, &rect) || !ClientToScreen(window, &pt)) return 3;
    unsigned dpi = GetDpiForSystem();
    printf("Remote HWND %zu-bit, %u DPI: (%ld,%ld)-(%ld,%ld), client=(%ld,%ld)\n",
           sizeof(void *) * 8, dpi, rect.left, rect.top, rect.right, rect.bottom, pt.x, pt.y);
    if (!ScreenToClient(window, &pt) || pt.x || pt.y) return 4;
    if (dpi != 96u * scale) return 5;
    pt.x = pt.y = 0;
    if (!ClientToScreen(window, &pt)) return 6;
    return rect.left != -100 * scale || rect.top != -40 * scale ||
           rect.right != 220 * scale || rect.bottom != 160 * scale ||
           pt.x != rect.left || pt.y != rect.top;
}

int main(int argc, char **argv)
{
    if (argc == 3)
        return read_remote((HWND)(uintptr_t)strtoul(argv[1], NULL, 10), atoi(argv[2]));
    const int scale = argc == 2 ? 2 : 1;
    if (scale == 2 && !SetProcessDPIAware()) return 7;
    HWND hwnd = CreateWindowW(L"STATIC", L"Arclight DPI", WS_POPUP, -100 * scale, -40 * scale,
                              320 * scale, 200 * scale, NULL, NULL, GetModuleHandleW(NULL), NULL);
    RECT local;
    if (!hwnd || !GetWindowRect(hwnd, &local)) return 8;
    if (local.left != -100 * scale || local.top != -40 * scale ||
        local.right != 220 * scale || local.bottom != 160 * scale) return 9;
    WCHAR path[4096], cmd[128];
    DWORD length = GetModuleFileNameW(NULL, path, 4096);
    if (!length || length >= 4096) return 10;
    swprintf(cmd, 128, L"ArcDPI %lu %d", (unsigned long)(uintptr_t)hwnd, 3 - scale);
    STARTUPINFOW si = {0};
    si.cb = sizeof(si);
    PROCESS_INFORMATION pi;
    if (!CreateProcessW(path, cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) return 11;
    CloseHandle(pi.hThread);
    DWORD result;
    if (WaitForSingleObject(pi.hProcess, 20000) != WAIT_OBJECT_0 ||
        !GetExitCodeProcess(pi.hProcess, &result)) return 12;
    CloseHandle(pi.hProcess);
    DestroyWindow(hwnd);
    return (int)result;
}
