/* SPDX-License-Identifier: LGPL-2.1-or-later
 * Thread pool for a Windows game: one private work event and 15 shared
 * cancellation / scene change events per worker. Every dispatch must be
 * acknowledged by the addressed thread before another event is published.
 */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <stdlib.h>
#include <stdio.h>
#include <stdint.h>
#define CHECK(x) do { if (!(x)) { fprintf(stderr,"dispatch:%d %s (%lu)\n",__LINE__,#x,GetLastError()); ExitProcess(1); } } while (0)
enum { QUEUES = 16, MAX_WORKERS = 64, JOBS = 4000, WARMUP = 300 };
struct worker {
    HANDLE event[QUEUES];
    HANDLE thread;
    LONG count;
    LONG index;
};
static struct worker pool[MAX_WORKERS];
static HANDLE ready, done;
static LONG last;
static int64_t delta[JOBS];
static DWORD WINAPI service(void *data) {
    struct worker *w=(struct worker *)data;
    CHECK(ReleaseSemaphore(ready,1,NULL));
    for (;;) {
        DWORD slot=WaitForMultipleObjects(QUEUES,w->event,FALSE,15000);
        if (slot == WAIT_OBJECT_0) return 0;
        CHECK(slot == WAIT_OBJECT_0+QUEUES-1);
        InterlockedIncrement(&w->count);
        InterlockedExchange(&last,w->index);
        CHECK(SetEvent(done));
    }
}
static int compare(const void *a,const void *b) {
    int64_t x=*(const int64_t *)a,y=*(const int64_t *)b;
    return (x>y)-(x<y);
}
static void test(unsigned workers) {
    LARGE_INTEGER freq,start={0},end={0},prev={0};
    HANDLE shared[QUEUES-1];
    unsigned planned[MAX_WORKERS]={0};
    uint32_t digest=0;
    ready=CreateSemaphoreW(NULL,0,workers,NULL);
    done=CreateEventW(NULL,FALSE,FALSE,NULL);
    CHECK(ready && done && QueryPerformanceFrequency(&freq));
    for (int k=0;k<QUEUES-1;k++) CHECK((shared[k]=CreateEventW(NULL,TRUE,FALSE,NULL)));
    for (unsigned i=0;i<workers;i++) {
        struct worker *w=&pool[i];
        w->index=i;
        w->count=0;
        for(int k=0;k<QUEUES-1;k++) w->event[k]=shared[k];
        CHECK((w->event[QUEUES-1]=CreateEventW(NULL,FALSE,FALSE,NULL)));
        CHECK((w->thread=CreateThread(NULL,0,service,w,0,NULL)));
    }
    for (unsigned i=0;i<workers;i++) CHECK(WaitForSingleObject(ready,10000)==WAIT_OBJECT_0);
    for (int i=-WARMUP;i<JOBS;i++) {
        if (!i) {QueryPerformanceCounter(&start);prev=start;}
        unsigned index=(((unsigned)(i+WARMUP))*37u+3)%workers;
        planned[index]++;
        InterlockedExchange(&last,-1);
        CHECK(SetEvent(pool[index].event[QUEUES-1]));
        CHECK(WaitForSingleObject(done,5000)==WAIT_OBJECT_0);
        CHECK(InterlockedCompareExchange(&last,0,0)==(LONG)index);
        digest=digest*31+index;
        if (i>=0) {
            QueryPerformanceCounter(&end);
            delta[i]=end.QuadPart-prev.QuadPart;
            prev=end;
        }
    }
    CHECK(SetEvent(shared[0]));
    for (unsigned i=0;i<workers;i++) {
        struct worker *w=&pool[i];
        CHECK(WaitForSingleObject(w->thread,5000)==WAIT_OBJECT_0);
        CHECK((unsigned)w->count==planned[i]);
        CHECK(CloseHandle(w->thread) && CloseHandle(w->event[QUEUES-1]));
    }
    for (int k=0;k<QUEUES-1;k++) CHECK(CloseHandle(shared[k]));
    CHECK(CloseHandle(ready) && CloseHandle(done));
    qsort(delta,JOBS,sizeof(*delta),compare);
    double us=1000000.0/freq.QuadPart;
    printf("Dispatch: workers=%u jobs=%d digest=%08x mean_us=%.3f median_us=%.3f p99_us=%.3f\n",
        workers,JOBS,digest,us*(end.QuadPart-start.QuadPart)/JOBS,
        us*delta[JOBS/2-1],us*delta[JOBS*99/100-1]);
}
int main(void) {
    test(4);
    test(16);
    test(64);
    return 0;
}
