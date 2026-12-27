/* SPDX-License-Identifier: LGPL-2.1-or-later
 * Paired Windows API tests. Keep the WineCX deviations observable instead of
 * treating a known-bad result as the oracle. No user input or dialogs. */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

struct timer_info { LARGE_INTEGER remaining; BOOLEAN signaled; };
__declspec(dllimport) LONG NTAPI NtQueryTimer(HANDLE, ULONG, void *, ULONG, ULONG *);
static int reference;
#define CHECK(e) do { if (!(e)) { fprintf(stderr, "timer:%d %s failed (Win32 %lu)\n", __LINE__, #e, GetLastError()); exit(1); } } while(0)
static unsigned callbacks;
static uint64_t last_callback;
static DWORD main_tid;

static uint64_t now(void)
{
    FILETIME ft;
    GetSystemTimeAsFileTime(&ft);
    return ((uint64_t)ft.dwHighDateTime << 32) | ft.dwLowDateTime;
}
static void CALLBACK on_timer(void *argument, DWORD low, DWORD high)
{
    CHECK(argument == &callbacks && GetCurrentThreadId() == main_tid);
    callbacks++;
    last_callback = ((uint64_t)high << 32) | low;
}

static struct timer_info query(HANDLE h)
{
    ULONG got = 0;
    struct timer_info info = {0};
    CHECK(!NtQueryTimer(h, 0, &info, sizeof(info), &got));
    CHECK(got == sizeof(info));
    return info;
}

static void reset_test(void)
{
    LARGE_INTEGER early = { .QuadPart = -10000 }, late = { .QuadPart = -90000000 };
    HANDLE a = CreateWaitableTimerW(NULL, FALSE, L"arc.timer.A");
    HANDLE b = OpenWaitableTimerW(SYNCHRONIZE | TIMER_QUERY_STATE, FALSE, L"arc.timer.A");
    CHECK(a && b && !query(a).signaled);
    CHECK(!SetWaitableTimer(b, &early, 0, NULL, NULL, FALSE));
    CHECK(SetWaitableTimer(a, &early, 0, NULL, NULL, FALSE));
    CHECK(WaitForSingleObject(b, 3000) == WAIT_OBJECT_0);
    CHECK(WaitForSingleObject(a, 0) == WAIT_TIMEOUT);
    int stale = query(b).signaled;
    CHECK(SetWaitableTimer(a, &early, 0, NULL, NULL, FALSE));
    for (unsigned i=0; i < 300 && !query(a).signaled; ++i) Sleep(2);
    Sleep(25);
    CHECK(query(a).signaled);
    CHECK(SetWaitableTimer(a, &late, 0, NULL, NULL, FALSE));
    CHECK(query(a).remaining.QuadPart > 0);
    int rearmed = WaitForSingleObject(b, 0) == WAIT_TIMEOUT;
    fprintf(stderr, "Timer %s: stale state after auto wait=%d, unsignaled on rearm=%d\n",
            reference ? "reference" : "Rust", stale, rearmed);
    if (!reference) CHECK(!stale && rearmed);
    CHECK(CancelWaitableTimer(a) && CloseHandle(b) && CloseHandle(a));
}

static void periodic_test(BOOL manual)
{
    LARGE_INTEGER early = { .QuadPart = -10000 }, late = { .QuadPart = -90000000 };
    HANDLE t = CreateWaitableTimerW(NULL, manual, NULL);
    CHECK(t);
    callbacks = 0;
    uint64_t before = now();
    CHECK(SetWaitableTimer(t, &early, 15, on_timer, &callbacks, FALSE));
    ULONGLONG start = GetTickCount64();
    while (callbacks < 4 && GetTickCount64() - start < 1200) {
        DWORD wait = SleepEx(80, TRUE);
        if (!wait && reference && manual && callbacks == 1) break;
        CHECK(!wait || wait == WAIT_IO_COMPLETION);
    }
    int utc = last_callback + 100000 >= before && last_callback <= now() + 100000;
    fprintf(stderr, "Timer %s: %s periodic APCs=%u, UTC FILETIME=%d\n",
            reference ? "reference" : "Rust", manual ? "manual" : "automatic", callbacks, utc);
    CHECK(callbacks > 0);
    if (!reference || !manual) CHECK(callbacks == 4);
    if (!reference) CHECK(utc);
    CHECK(WaitForSingleObject(t, 3000) == WAIT_OBJECT_0);
    Sleep(35);
    CHECK(CancelWaitableTimer(t));
    unsigned before_cancel = callbacks;
    CHECK(SleepEx(35, TRUE) == 0 && callbacks == before_cancel);
    if (manual) CHECK(WaitForSingleObject(t, 0) == WAIT_OBJECT_0 && query(t).signaled);
    CHECK(SetWaitableTimer(t, &late, 0, NULL, NULL, FALSE));
    if (manual || !reference) CHECK(WaitForSingleObject(t, 0) == WAIT_TIMEOUT);
    CHECK(CancelWaitableTimer(t) && CloseHandle(t));
}

static void lifetime(void)
{
    LARGE_INTEGER absolute = { .QuadPart = now() + 300000 };
    HANDLE timer = CreateWaitableTimerW(NULL, FALSE, NULL);
    CHECK(timer && SetWaitableTimer(timer, &absolute, 15, NULL, NULL, FALSE));
    for (unsigned i=0; i<4; i++) CHECK(WaitForSingleObject(timer, 3000) == WAIT_OBJECT_0);
    CHECK(CancelWaitableTimer(timer) && CloseHandle(timer));
    LARGE_INTEGER delay = { .QuadPart = -1000000000 };
    for (unsigned i=0; i<1024; i++) {
        HANDLE h = CreateWaitableTimerW(NULL, i&1, NULL);
        CHECK(h && SetWaitableTimer(h, &delay, 8, on_timer, &callbacks, FALSE));
        if (i%2) CHECK(CancelWaitableTimer(h));
        CHECK(CloseHandle(h));
    }
    CHECK(SleepEx(5, TRUE) == 0);
}
int main(int argc, char **argv)
{
    reference = argc > 1 && !strcmp(argv[1], "--reference");
    main_tid = GetCurrentThreadId();
    reset_test();
    periodic_test(FALSE);
    periodic_test(TRUE);
    lifetime();
    printf("Timers %u-bit: named, rights, periodic, APC, cancellation, 1024 lifetimes passed\n",
        (unsigned)sizeof(void*)*8);
    return 0;
}
