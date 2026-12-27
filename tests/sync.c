/* Exercise the actual ntdll / wineserver wait path with and without MSync. */
#define WIN32_LEAN_AND_MEAN
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <stdio.h>
#include <string.h>
enum { ROUNDS = 2000, THREADS = 4, PERMITS = 1000, LIMIT_MS = 20000 };
#define REQUIRE(e) do { if (!(e)) { fprintf(stderr, "sync:%d %s (winerr=%lu)\n", \
    __LINE__, #e, GetLastError()); return 1; } } while (0)

struct exchange { HANDLE first, second, cancel; };
static DWORD WINAPI respond(void *arg)
{
    struct exchange *pair = arg;
    HANDLE objects[2] = {pair->cancel, pair->first};
    for (int i = 0; i < ROUNDS; ++i)
    {
        REQUIRE(WaitForMultipleObjects(2, objects, FALSE, LIMIT_MS) == WAIT_OBJECT_0 + 1);
        REQUIRE(SetEvent(pair->second));
    }
    return 0;
}
static int exchange(void)
{
    struct exchange pair = {
        CreateEventW(NULL, FALSE, FALSE, NULL),
        CreateEventW(NULL, FALSE, FALSE, NULL),
        CreateEventW(NULL, TRUE, FALSE, NULL)
    };
    HANDLE thread = CreateThread(NULL, 0, respond, &pair, 0, NULL);
    DWORD code = 1;
    REQUIRE(thread != NULL);
    for (int i = 0; i < ROUNDS; ++i)
    {
        REQUIRE(SetEvent(pair.first));
        REQUIRE(WaitForSingleObject(pair.second, LIMIT_MS) == WAIT_OBJECT_0);
        REQUIRE(WaitForSingleObject(pair.second, 0) == WAIT_TIMEOUT);
    }
    REQUIRE(WaitForSingleObject(thread, LIMIT_MS) == WAIT_OBJECT_0);
    REQUIRE(GetExitCodeThread(thread, &code) && !code);
    REQUIRE(CloseHandle(thread) && CloseHandle(pair.first) && CloseHandle(pair.second) && CloseHandle(pair.cancel));
    return 0;
}
struct counter {HANDLE permits, guard, ready; LONG value;};
static DWORD WINAPI consume(void *arg)
{
    struct counter *c = arg;
    HANDLE objects[3] = {c->ready, c->permits, c->guard};
    for (int i = 0; i < PERMITS; ++i)
    {
        REQUIRE(WaitForMultipleObjects(3, objects, TRUE, LIMIT_MS) == WAIT_OBJECT_0);
        REQUIRE(WaitForSingleObject(c->guard, 0) == WAIT_OBJECT_0);
        ++c->value;
        REQUIRE(ReleaseMutex(c->guard));
        REQUIRE(ReleaseMutex(c->guard));
    }
    return 0;
}
static int wait_all(void)
{
    struct counter c = {CreateSemaphoreW(NULL, 0, THREADS * PERMITS, NULL),
                        CreateMutexW(NULL, FALSE, NULL), CreateEventW(NULL, TRUE, FALSE, NULL), 0};
    HANDLE threads[THREADS];
    LONG old = -1;
    REQUIRE(c.permits && c.guard && c.ready);
    for (int i = 0; i < THREADS; ++i)
    {
        threads[i] = CreateThread(NULL, 0, consume, &c, 0, NULL);
        REQUIRE(threads[i] != NULL);
    }
    REQUIRE(ReleaseSemaphore(c.permits, THREADS * PERMITS, &old) && old == 0);
    REQUIRE(!ReleaseSemaphore(c.permits, 1, NULL) && GetLastError() == ERROR_TOO_MANY_POSTS);
    REQUIRE(SetEvent(c.ready));
    REQUIRE(WaitForMultipleObjects(THREADS, threads, TRUE, LIMIT_MS) == WAIT_OBJECT_0);
    for (int i = 0; i < THREADS; ++i)
    {
        DWORD code = 1;
        REQUIRE(GetExitCodeThread(threads[i], &code) && !code);
        REQUIRE(CloseHandle(threads[i]));
    }
    REQUIRE(c.value == THREADS * PERMITS);
    REQUIRE(WaitForSingleObject(c.permits, 0) == WAIT_TIMEOUT);
    REQUIRE(WaitForSingleObject(c.ready, 0) == WAIT_OBJECT_0);
    REQUIRE(ResetEvent(c.ready) && WaitForSingleObject(c.ready, 1) == WAIT_TIMEOUT);
    REQUIRE(CloseHandle(c.ready) && CloseHandle(c.guard) && CloseHandle(c.permits));
    return 0;
}

static DWORD WINAPI abandon(void *mutex)
{
    REQUIRE(WaitForSingleObject(mutex, LIMIT_MS) == WAIT_OBJECT_0);
    REQUIRE(WaitForSingleObject(mutex, 0) == WAIT_OBJECT_0);
    return 0;
}

static volatile LONG notified;
static VOID CALLBACK alert(ULONG_PTR context)
{
    if (context == 42) InterlockedIncrement(&notified);
}
static int special(int reference)
{
    HANDLE mutex = CreateMutexW(NULL, FALSE, NULL);
    HANDLE thread = CreateThread(NULL, 0, abandon, mutex, 0, NULL);
    HANDLE slots[MAXIMUM_WAIT_OBJECTS];
    REQUIRE(thread && WaitForSingleObject(thread, LIMIT_MS) == WAIT_OBJECT_0);
    REQUIRE(WaitForSingleObject(mutex, LIMIT_MS) == WAIT_ABANDONED_0);
    REQUIRE(ReleaseMutex(mutex));
    REQUIRE(!ReleaseMutex(mutex) && GetLastError() == ERROR_NOT_OWNER);
    REQUIRE(CloseHandle(thread) && CloseHandle(mutex));
    for (int i = 0; i < MAXIMUM_WAIT_OBJECTS; ++i)
    {
        slots[i] = CreateEventW(NULL, FALSE, FALSE, NULL);
        REQUIRE(slots[i]);
    }
    REQUIRE(SetEvent(slots[MAXIMUM_WAIT_OBJECTS - 1]));
    REQUIRE(QueueUserAPC(alert, GetCurrentThread(), 42));
    DWORD first = WaitForMultipleObjectsEx(MAXIMUM_WAIT_OBJECTS, slots, FALSE, LIMIT_MS, TRUE);
    if (reference) {
        printf("Reference alertable wait: first=%lu, callback=%ld\n", first, notified);
        REQUIRE(first == WAIT_OBJECT_0 + MAXIMUM_WAIT_OBJECTS - 1 && !notified);
        REQUIRE(SleepEx(0, TRUE) == WAIT_IO_COMPLETION);
        REQUIRE(SetEvent(slots[MAXIMUM_WAIT_OBJECTS - 1]));
    }
    else REQUIRE(first == WAIT_IO_COMPLETION);
    REQUIRE(notified == 1);
    REQUIRE(WaitForMultipleObjects(MAXIMUM_WAIT_OBJECTS, slots, FALSE, LIMIT_MS) == WAIT_OBJECT_0 + MAXIMUM_WAIT_OBJECTS - 1);
    REQUIRE(WaitForMultipleObjectsEx(MAXIMUM_WAIT_OBJECTS, slots, FALSE, 5, TRUE) == WAIT_TIMEOUT);
    for (int i = 0; i < MAXIMUM_WAIT_OBJECTS; ++i) REQUIRE(CloseHandle(slots[i]));
    return 0;
}

int main(int argc, char **argv)
{
    LARGE_INTEGER start, first, second, frequency;
    int reference = argc > 1 && !strcmp(argv[1], "--reference-early-signal");
    QueryPerformanceFrequency(&frequency);
    QueryPerformanceCounter(&start);
    if (exchange()) return 1;
    QueryPerformanceCounter(&first);
    if (wait_all()) return 1;
    QueryPerformanceCounter(&second);
    if (special(reference)) return 1;
    printf("Win32 waits %u-bit: %d handoffs, %d WaitAll, abandoned mutex, APC, 64 slots, 0 failures\n",
           8u * (unsigned)sizeof(void *), ROUNDS, THREADS * PERMITS);
    if (argc > 1 && !reference)
        printf("us %.2f %.2f\n", 1e6 * (first.QuadPart - start.QuadPart) / frequency.QuadPart / ROUNDS,
               1e6 * (second.QuadPart - first.QuadPart) / frequency.QuadPart / (THREADS * PERMITS));
    return 0;
}
