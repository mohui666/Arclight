/* Same poll loop and timeout ABI compiled with both versions of WineCX fd.c.
 * Use virtual time for parity, and real elapsed time only for optional timing.
 */
#include <assert.h>
#include <limits.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <time.h>
#include "ntstatus.h"
#include "winternl.h"
#include "file.h"

void *mem_alloc(size_t size)
{
    void *p = malloc(size);
    assert(p);
    return p;
}

void arc_set_error(uint32_t e)
{
    fprintf(stderr, "unexpected error %x\n", e);
    abort();
}

#include "timeout-impl.h"

static uint32_t seed = 512;
static uint32_t next(void)
{
    seed ^= seed << 13;
    seed ^= seed >> 17;
    seed ^= seed << 5;
    return seed;
}

static struct timeout_user *handles[65536];
static uint64_t callbacks;
static int trace = 1;
static void record(uint64_t value)
{
    if (trace && fwrite(&value, sizeof(value), 1, stdout) != 1)
        abort();
}

static void fire(void *p)
{
    uintptr_t id = (uintptr_t)p;
    handles[id] = NULL;
    callbacks++;
    record(id);
}

static void put(unsigned i, int64_t due, timeout_callback fn)
{
    assert(!handles[i]);
    handles[i] = add_timeout_user(due, fn, (void *)(uintptr_t)i);
    assert(handles[i]);
}

static void cancel(unsigned i)
{
    if (handles[i])
    {
        remove_timeout_user(handles[i]);
        handles[i] = NULL;
    }
}

static void reschedule(void *p)
{
    fire(p);
    cancel(9);
    put(11, 0, fire);
}

static int poll_clock(void)
{
    struct timespec ts = {-1, -1};
    int ms = get_next_timeout(&ts);
    record(ms);
    record(ts.tv_sec);
    record(ts.tv_nsec);
    return ms;
}

static void parity(void)
{
    current_time = 1000000000000;
    monotonic_time = 200000000;
    assert(poll_clock() == -1);
    /* 10 fires before 9 on a tie. It cancels the already detached 9 and
       adds 11 for the next iteration, never dispatching recursively. */
    put(9, -200, fire);
    put(10, -200, reschedule);
    put(12, current_time - 1, fire);
    monotonic_time += 200;
    assert(poll_clock() == 0 && callbacks == 2);
    assert(poll_clock() == -1 && callbacks == 3);
    put(15, -((int64_t)INT_MAX * 10000 + 1), fire);
    assert(poll_clock() == INT_MAX);
    cancel(15);
    for (unsigned step = 1; step <= 50000; ++step)
    {
        unsigned i = next() % 2048;
        cancel(i);
        if ((next() % 5) != 0)
        {
            int64_t wait = (int64_t)(next() % 500) * 1001;
            int64_t when = next() & 1 ? current_time + wait : -wait;
            put(i, when, fire);
        }
        if (!(step % 7))
        {
            monotonic_time += next() % 4000;
            current_time += (int64_t)(next() % 6000) - 1200;
            user_shared_data = (step & 1) ? (void *)&seed : NULL;
            poll_clock();
        }
    }
    user_shared_data = NULL;
    monotonic_time += TICKS_PER_SEC;
    current_time += TICKS_PER_SEC;
    assert(poll_clock() == -1);
    for (unsigned i = 0; i < 2048; i++)
        assert(!handles[i]);
    fprintf(stderr, "50000 operations, %llu callbacks\n", (unsigned long long)callbacks);
}

static double elapsed(void)
{
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return (double)t.tv_sec + t.tv_nsec * 1e-9;
}

static void benchmark(unsigned count, unsigned runs)
{
    assert(count && count <= 65536 && runs);
    trace = 0;
    current_time = 1000000000000;
    monotonic_time = 200000000;
    double start = elapsed();
    for (unsigned r = 0; r < runs; ++r)
    {
        for (unsigned i = 0; i < count; ++i)
            put(i, -(int64_t)(next() % 1000000), fire);
        for (unsigned i = 0; i < count; i += 3)
            cancel(i);
        monotonic_time += 1000000;
        assert(get_next_timeout(NULL) == -1);
    }
    double total = elapsed() - start;
    assert(callbacks == (uint64_t)runs * (count - (count + 2) / 3));
    printf("%u\t%u\t%llu\t%.6f\n", count, runs, (unsigned long long)callbacks, total);
}

int main(int argc, char **argv)
{
    if (argc == 3)
        benchmark(atoi(argv[1]), atoi(argv[2]));
    else
        parity();
#ifdef CHECK_rust
    free_timeouts();
#endif
    return 0;
}
