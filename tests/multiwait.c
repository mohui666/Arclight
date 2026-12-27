/* SPDX-License-Identifier: LGPL-2.1-or-later
 * Compare the two real server lookup routines. The kernel wake is replaced by
 * an order-sensitive checksum. This is not a thread latency or FPS test.
 */
#include <assert.h>
#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

enum { width = 16, max_threads = 1024, repeat = 7 };
static struct msync_state { unsigned int id; } states[max_threads + 1];
static uint64_t digest;
static unsigned wakes;
static unsigned pins[max_threads + 1];
static struct msync_state *get_state(unsigned slot) {
    assert(slot && slot <= max_threads);
    return &states[slot];
}
static void wake_wait_slot(struct msync_state *slot) {
    digest = (digest ^ slot->id) * UINT64_C(1099511628211);
    wakes++;
}
static void remove_multi_waiter(unsigned id) {
    unsigned index = id % (max_threads + 1);
    assert(pins[index]);
    pins[index]--;
}

#include "multiwait-stock.h"
struct arc_multi;
extern struct arc_multi *arc_multi_new(void);
extern int arc_multi_add(struct arc_multi *, unsigned, const unsigned *, unsigned);
extern void arc_multi_remove(struct arc_multi *, unsigned, void (*)(unsigned));
extern void arc_multi_wake(const struct arc_multi *, unsigned, void (*)(unsigned));
void arc_set_error(unsigned code) { fprintf(stderr,"NTSTATUS %#x\n", code); abort(); }
static struct arc_multi *registry;

static void rust_wake(unsigned slot) { wake_wait_slot(get_state(slot)); }
static uint64_t now(void) { return clock_gettime_nsec_np(CLOCK_UPTIME_RAW); }

static void add(unsigned slot) {
    unsigned ids[width];
    struct msync_waiter *w = calloc(1, sizeof(*w));
    assert(w);
    for (unsigned j = 0; j < width; j++) {
        /* One shared object, one shared per group, and private events.
         * Include a duplicate in every 7th wait. */
        unsigned id = j == 0 ? 2000 : j == 1 ? 3000 + slot / 8 : 4000 + width * slot + j;
        if (slot % 7 == 0 && j == 5) id = 2000;
        ids[j] = id;
        pins[id % (max_threads + 1)] += 2;
    }
    w->shm_idxs = malloc(sizeof(ids));
    assert(w->shm_idxs);
    memcpy(w->shm_idxs, ids, sizeof(ids));
    w->slot_idx = slot;
    w->count = width;
    w->next = msync_waiters;
    msync_waiters = w;
    assert(arc_multi_add(registry, slot, ids, width));
}
static void erase(unsigned slot) {
    remove_waiter(slot, NULL);
    arc_multi_remove(registry, slot, remove_multi_waiter);
}
static void run(unsigned threads, int rust, unsigned steps) {
    digest = UINT64_C(14695981039346656037);
    wakes = 0;
    for (unsigned i=0;i<steps;i++) {
        unsigned slot = (i * 613u + i / 17u) % threads + 1;
        unsigned object = i % 64 == 0 ? 2000 : i % 8 == 0 ? 3000 + slot / 8 :
            i % 3 == 0 ? 100000 : 4000 + slot * width + width-1;
        if (rust) arc_multi_wake(registry, object, rust_wake);
        else wake_waiters_for_object(object);
    }
}
static int compare(const void *a,const void *b) {
    double x=*(const double *)a,y=*(const double *)b;
    return (x>y)-(x<y);
}

static void bench(unsigned threads) {
    const unsigned steps = 1000000 / threads + 1000;
    double samples[2][repeat];
    unsigned count=0;
    uint64_t expected=0;
    for (unsigned i=1; i<=threads; i++) add(i);
    for (unsigned i=1; i<=threads; i+=3) { erase(i); add(i); }
    for (int n=-1;n<repeat;n++) {
        for (int pass=0;pass<2;pass++) {
            int rust=(n+pass+1)%2;
            uint64_t start=now();
            run(threads, rust, steps);
            uint64_t elapsed=now()-start;
            if (n<0 && pass==0) { expected=digest; count=wakes; }
            assert(count && expected==digest && count==wakes);
            if (n>=0) samples[rust][n]=(double)elapsed / steps;
        }
    }
    for (int i=0;i<2;i++) qsort(samples[i],repeat,sizeof(double),compare);
    printf("threads=%u objects=%u lookups=%u wakes=%u checksum=%016" PRIx64
           " stock_ns=%.2f rust_ns=%.2f\n",threads,width,steps,count,expected,
           samples[0][repeat/2],samples[1][repeat/2]);
    for (unsigned i=1; i<=threads; i++) erase(i);
    for (unsigned i=0; i<=max_threads;i++) assert(!pins[i]);
    assert(!msync_waiters);
}
int main(void) {
    registry=arc_multi_new();
    assert(registry);
    for (unsigned i=1;i<=max_threads;i++) states[i].id=i;
    bench(1);
    bench(8);
    bench(64);
    bench(256);
    bench(1024);
    return 0;
}
