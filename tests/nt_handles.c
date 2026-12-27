/* Win32 observable NT object semantics, with a real restricted child list. */
#define WIN32_LEAN_AND_MEAN
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

static unsigned failures;
#define CHECK(test) do { if (!(test)) { \
    fprintf(stderr, "handle check %d: %s (winerr=%lu)\n", __LINE__, #test, GetLastError()); \
    ++failures; } } while (0)

static void duplicate_and_protect(void)
{
    HANDLE proc = GetCurrentProcess(), dup = NULL, event, restricted = NULL;
    DWORD flags = 0;
    event = CreateEventW(NULL, TRUE, FALSE, NULL);
    CHECK(event != NULL);
    CHECK(SetHandleInformation(event, HANDLE_FLAG_INHERIT | HANDLE_FLAG_PROTECT_FROM_CLOSE, 3));
    CHECK(GetHandleInformation(event, &flags));
    CHECK(flags == 3);
    CHECK(!CloseHandle(event));
    CHECK(GetHandleInformation(event, &flags) && flags == 3);
    CHECK(SetHandleInformation(event, HANDLE_FLAG_PROTECT_FROM_CLOSE, 0));
    CHECK(GetHandleInformation(event, &flags) && flags == HANDLE_FLAG_INHERIT);
    CHECK(DuplicateHandle(proc, event, proc, &dup, 0, FALSE, DUPLICATE_SAME_ACCESS));
    CHECK(GetHandleInformation(dup, &flags) && !flags);
    CHECK(DuplicateHandle(proc, event, proc, &restricted, SYNCHRONIZE, FALSE, 0));
    CHECK(!SetEvent(restricted) && GetLastError() == ERROR_ACCESS_DENIED);
    CHECK(SetEvent(event));
    CHECK(WaitForSingleObject(restricted, 0) == WAIT_OBJECT_0);
    CHECK(WaitForSingleObject(dup, 0) == WAIT_OBJECT_0);
    CHECK(CloseHandle(restricted));
    CHECK(!GetHandleInformation(restricted, &flags));
    CHECK(CloseHandle(dup));
    CHECK(DuplicateHandle(proc, event, proc, &dup, 0, FALSE, DUPLICATE_SAME_ACCESS | DUPLICATE_CLOSE_SOURCE));
    CHECK(WaitForSingleObject(dup, 0) == WAIT_OBJECT_0);
    CHECK(CloseHandle(dup));
    CHECK(!GetHandleInformation(event, &flags));
    CHECK(DuplicateHandle(proc, GetCurrentThread(), proc, &dup, 0, FALSE, DUPLICATE_SAME_ACCESS));
    CHECK(GetThreadId(dup) == GetCurrentThreadId());
    CHECK(CloseHandle(dup));
}

static void growth_and_recycling(void)
{
    enum { COUNT = 4133 };
    HANDLE process = GetCurrentProcess();
    HANDLE object = CreateEventW(NULL, TRUE, FALSE, NULL);
    HANDLE list[COUNT] = {0};
    for (int i = 0; i < COUNT; ++i)
        CHECK(DuplicateHandle(process, object, process, &list[i], 0, FALSE, DUPLICATE_SAME_ACCESS));
    for (int i = COUNT - 1; i >= 0; i -= 2)
        CHECK(CloseHandle(list[i]));
    for (int i = 0; i < COUNT; i += 2)
    {
        HANDLE temp = NULL;
        CHECK(DuplicateHandle(process, object, process, &temp, 0, FALSE, DUPLICATE_SAME_ACCESS));
        CHECK(temp == list[i]);
        list[i] = temp;
    }
    CHECK(SetEvent(list[COUNT - 1]));
    CHECK(WaitForSingleObject(list[0], 2500) == WAIT_OBJECT_0);
    for (int i = COUNT - 1; i >= 0; --i)
        CHECK(CloseHandle(list[i]));
    CHECK(CloseHandle(object));
}

static HANDLE value(const char *arg)
{
    return (HANDLE)(uintptr_t)strtoull(arg, NULL, 10);
}

static void inheritance(int filtered)
{
    SECURITY_ATTRIBUTES sa = {sizeof(sa), NULL, TRUE};
    HANDLE first = CreateEventW(&sa, TRUE, FALSE, NULL);
    HANDLE second = CreateEventW(&sa, TRUE, FALSE, NULL);
    STARTUPINFOEXW startup = {0};
    PROCESS_INFORMATION child = {0};
    WCHAR self[MAX_PATH], cmd[2 * MAX_PATH];
    SIZE_T bytes = 0;
    DWORD code = 1;
    startup.StartupInfo.cb = filtered ? sizeof(startup) : sizeof(STARTUPINFOW);
    CHECK(GetModuleFileNameW(NULL, self, MAX_PATH) > 0);
    if (filtered)
    {
        InitializeProcThreadAttributeList(NULL, 1, 0, &bytes);
        startup.lpAttributeList = HeapAlloc(GetProcessHeap(), 0, bytes);
        CHECK(startup.lpAttributeList != NULL);
        if (!startup.lpAttributeList) return;
        CHECK(InitializeProcThreadAttributeList(startup.lpAttributeList, 1, 0, &bytes));
        CHECK(UpdateProcThreadAttribute(startup.lpAttributeList, 0, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
                                        &first, sizeof(first), NULL, NULL));
    }
    swprintf(cmd, 2 * MAX_PATH, L"\"%ls\" child %u %u %d", self,
             (unsigned)(uintptr_t)first, (unsigned)(uintptr_t)second, filtered);
    CHECK(CreateProcessW(self, cmd, NULL, NULL, TRUE, filtered ? EXTENDED_STARTUPINFO_PRESENT : 0,
                         NULL, NULL, &startup.StartupInfo, &child));
    if (child.hProcess)
    {
        CHECK(WaitForSingleObject(child.hProcess, 15000) == WAIT_OBJECT_0);
        CHECK(GetExitCodeProcess(child.hProcess, &code) && !code);
        CHECK(WaitForSingleObject(first, 0) == WAIT_OBJECT_0);
        CHECK(WaitForSingleObject(second, 0) == (filtered ? WAIT_TIMEOUT : WAIT_OBJECT_0));
        CHECK(CloseHandle(child.hThread));
        CHECK(CloseHandle(child.hProcess));
    }
    if (filtered)
    {
        DeleteProcThreadAttributeList(startup.lpAttributeList);
        HeapFree(GetProcessHeap(), 0, startup.lpAttributeList);
    }
    CHECK(CloseHandle(first));
    CHECK(CloseHandle(second));
}

int main(int argc, char **argv)
{
    if (argc == 5)
    {
        CHECK(SetEvent(value(argv[2])));
        if (atoi(argv[4])) CHECK(!SetEvent(value(argv[3])));
        else CHECK(SetEvent(value(argv[3])));
        return failures != 0;
    }
    duplicate_and_protect();
    growth_and_recycling();
    inheritance(0);
    inheritance(1);
    printf("NT handles %u-bit: 4133 slots, duplicate/protect/rights, 2 child modes, %u failures\n",
           (unsigned)sizeof(void *) * 8, failures);
    return failures != 0;
}
