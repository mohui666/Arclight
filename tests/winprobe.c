/* End-to-end ABI and glyph smoke test. Compiled as PE32 and PE32+. */
#define WIN32_LEAN_AND_MEAN
#define UNICODE
#include <windows.h>
#include <stdio.h>
#include <stdint.h>
#include <wchar.h>

static unsigned errors;
#define VERIFY(expr)                                                                                       \
    do                                                                                                     \
    {                                                                                                      \
        if (!(expr))                                                                                       \
        {                                                                                                  \
            fprintf(stderr, "FAIL %d: %s (error %lu)\n", __LINE__, #expr, GetLastError());                 \
            errors++;                                                                                      \
        }                                                                                                  \
    } while (0)

/* Missing glyphs frequently have identical extents. Rasterize the actual
 * GDI run, and test that distinct Han characters produce distinct outlines. */
static int font_probe(HDC dc, LPCWSTR name, const unsigned *buf)
{
    HFONT f = CreateFontW(-28, 0, 0, 0, FW_NORMAL, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS,
                          CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, DEFAULT_PITCH | FF_DONTCARE, name);
    HGDIOBJ old = SelectObject(dc, f);
    const wchar_t text[] = L"弧光服务安装游戏";
    unsigned hashes[8] = {0};
    int distinct = 0;
    for (unsigned i = 0; i < 8; i++)
    {
        PatBlt(dc, 0, 0, 64, 64, WHITENESS);
        TextOutW(dc, 0, 0, text + i, 1);
        GdiFlush();
        unsigned hash = 0, count = 0;
        for (int j = 0; j < 4096; j++)
        {
            unsigned pixel = buf[j] & 0xffffffu;
            if (pixel != 0xffffffu)
                count++;
            hash = hash * 31u + pixel;
        }
        int unique = !!count;
        for (unsigned k = 0; k < i; k++)
            if (hash == hashes[k])
                unique = 0;
        hashes[i] = hash;
        distinct += unique;
    }
    printf("font %-22ls  distinct Han glyphs = %d/8\n", name, distinct);
    SelectObject(dc, old);
    DeleteObject(f);
    return distinct;
}

static volatile LONG apc_count;
static void CALLBACK notify_timer(void *context, DWORD low, DWORD high)
{
    (void)low;
    (void)high;
    if (context == &apc_count)
        InterlockedIncrement(&apc_count);
}

static void exercise_timers(void)
{
    HANDLE handles[32];
    LARGE_INTEGER due;
    for (unsigned i = 0; i < 32; ++i)
    {
        handles[i] = CreateWaitableTimerW(NULL, FALSE, NULL);
        VERIFY(handles[i] != NULL);
        due.QuadPart = -(LONGLONG)((i % 7 + 1) * 10000);
        VERIFY(SetWaitableTimer(handles[i], &due, 0, NULL, NULL, FALSE));
    }
    VERIFY(WaitForMultipleObjects(32, handles, TRUE, 5000) == WAIT_OBJECT_0);
    for (unsigned i = 0; i < 32; ++i)
    {
        VERIFY(WaitForSingleObject(handles[i], 0) == WAIT_TIMEOUT);
        VERIFY(CloseHandle(handles[i]));
    }
    HANDLE timer = CreateWaitableTimerW(NULL, TRUE, NULL);
    due.QuadPart = -60LL * 10000000;
    VERIFY(SetWaitableTimer(timer, &due, 0, NULL, NULL, FALSE));
    VERIFY(CancelWaitableTimer(timer));
    VERIFY(WaitForSingleObject(timer, 15) == WAIT_TIMEOUT);
    FILETIME time;
    GetSystemTimeAsFileTime(&time);
    due.LowPart = time.dwLowDateTime;
    due.HighPart = (LONG)time.dwHighDateTime;
    due.QuadPart += 100000;
    VERIFY(SetWaitableTimer(timer, &due, 0, notify_timer, (void *)&apc_count, FALSE));
    VERIFY(SleepEx(5000, TRUE) == WAIT_IO_COMPLETION);
    VERIFY(apc_count == 1);
    VERIFY(WaitForSingleObject(timer, 1000) == WAIT_OBJECT_0);
    VERIFY(WaitForSingleObject(timer, 0) == WAIT_OBJECT_0);
    VERIFY(CloseHandle(timer));
    HANDLE periodic = CreateWaitableTimerW(NULL, FALSE, NULL);
    due.QuadPart = -10000;
    VERIFY(SetWaitableTimer(periodic, &due, 5, NULL, NULL, FALSE));
    for (int i = 0; i < 8; ++i)
        VERIFY(WaitForSingleObject(periodic, 2000) == WAIT_OBJECT_0);
    VERIFY(CancelWaitableTimer(periodic));
    VERIFY(CloseHandle(periodic));
}

int main(int argc, char **argv)
{
    (void)argv;
    SetProcessDPIAware();
    exercise_timers();
    printf("Windows %d-bit, DPI = %u, ACP = %u, desktop = %dx%d\n", (int)sizeof(void *) * 8,
           GetDpiForSystem(), GetACP(), GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
    ATOM a = GlobalAddAtomW(L"Arclight-ATOM-弧光");
    ATOM b = GlobalAddAtomW(L"arclight-atom-弧光");
    VERIFY(a >= 0xc000 && a == b);
    WCHAR text[128] = {0};
    VERIFY(GlobalGetAtomNameW(a, text, 128) && wcscmp(text, L"Arclight-ATOM-弧光") == 0);
    VERIFY(!GlobalDeleteAtom(a));
    VERIFY(GlobalFindAtomW(text) == b);
    VERIFY(!GlobalDeleteAtom(b));
    VERIFY(!GlobalFindAtomW(text));
    VERIFY(GlobalAddAtomW(L"#234") == 234);
    UINT msg = RegisterWindowMessageW(L"弧光-Arclight-Message");
    VERIFY(msg >= 0xc000 && msg == RegisterWindowMessageW(L"弧光-ARCLIGHT-Message"));
    HWND stale = NULL;
    for (int i = 0; i < 128; i++)
    {
        HWND wnd = CreateWindowExW(0, L"STATIC", L"ArclightTest", WS_POPUP, 0, 0, 320, 200, NULL, NULL,
                                   NULL, NULL);
        VERIFY(wnd != NULL && IsWindow(wnd));
        VERIFY(!IsWindow(stale));
        HRGN r = CreateRectRgn(10, 20, 100, 120), s = CreateRectRgn(60, 30, 180, 140);
        VERIFY(CombineRgn(r, r, s, RGN_XOR) == COMPLEXREGION);
        VERIFY(SetWindowRgn(wnd, r, FALSE) != 0);
        VERIFY(GetWindowRgn(wnd, s) == COMPLEXREGION);
        VERIFY(PtInRegion(s, 20, 40) && !PtInRegion(s, 70, 40) && PtInRegion(s, 160, 40));
        DeleteObject(s);
        VERIFY(DestroyWindow(wnd));
        VERIFY(!IsWindow(wnd));
        stale = wnd;
    }
    HDC dc = CreateCompatibleDC(NULL);
    BITMAPINFO bmi = {0};
    bmi.bmiHeader.biSize = sizeof(BITMAPINFOHEADER);
    bmi.bmiHeader.biWidth = 64;
    bmi.bmiHeader.biHeight = -64;
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    void *buf = NULL;
    HBITMAP bmp = CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &buf, NULL, 0);
    if (!bmp || !buf)
        return 2;
    HGDIOBJ old = SelectObject(dc, bmp);
    const wchar_t *faces[] = {
        L"Tahoma", L"Arial", L"Segoe UI", L"Microsoft Sans Serif", L"MS Shell Dlg", L"Microsoft YaHei UI",
        L"SimSun"};
    for (unsigned i = 0; i < sizeof(faces) / sizeof(*faces); ++i)
    {
        int n = font_probe(dc, faces[i], buf);
        if (argc > 1)
            VERIFY(n == 8);
    }
    SelectObject(dc, old);
    DeleteObject(bmp);
    DeleteDC(dc);
    printf("Win32 checks: %u failures\n", errors);
    return !!errors;
}
