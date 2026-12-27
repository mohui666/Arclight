/* Exercise the macOS open guard with an actual interruptible blocking open.
 * No protected files, access prompts or active Wine processes are needed.
 */
#include <assert.h>
#include <signal.h>
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <time.h>
#include "guard.h"
static volatile sig_atomic_t fired;
static volatile sig_atomic_t unrelated;
static pthread_t main_thread;
void start_watchdog(void) { fired = 0; alarm(3); }
void stop_watchdog(void) { alarm(0); }
int watchdog_triggered(void) { return fired; }
static void on_timeout(int signo)
{
    if (signo == SIGALRM) fired = 1;
    else unrelated = 1;
}
static void *interrupt_open(void *arg)
{
    (void)arg;
    usleep(120000);
    assert(!pthread_kill(main_thread, SIGUSR1));
    return NULL;
}
static double clock_s(void)
{
    struct timespec t;
    clock_gettime(CLOCK_MONOTONIC, &t);
    return t.tv_sec + t.tv_nsec * 1e-9;
}
int main(int argc, char **argv)
{
    assert(argc == 2);
    struct sigaction action = {0};
    sigemptyset(&action.sa_mask);
    action.sa_handler = on_timeout;
    assert(!sigaction(SIGALRM, &action, NULL));
    assert(!sigaction(SIGUSR1, &action, NULL));
    assert(arc_open(argv[1], O_RDONLY, 0, 5) == -1 && errno == ENOENT);
    for (int guard = 0; guard <= 1; guard++)
    {
        double start = clock_s();
        for (unsigned i = 0; i < 50000; i++)
        {
            int fd = guard ? arc_open("/dev/null", O_RDONLY, 0, 5) : open("/dev/null", O_RDONLY);
            assert(fd != -1 && !close(fd));
        }
        fprintf(stderr, "%s: %.2f us/open\n", guard ? "guarded" : "normal", (clock_s() - start) * 20.0);
    }
    assert(mkfifo(argv[1], 0600) == 0);
    pthread_t sender;
    main_thread = pthread_self();
    assert(!pthread_create(&sender, NULL, interrupt_open, NULL));
    double start = clock_s();
    const int fd = arc_open(argv[1], O_RDONLY, 0, 5);
    assert(fd == -1 && errno == EINTR && fired && unrelated);
    assert(clock_s() - start >= 2.9);
    assert(!pthread_join(sender, NULL));
    fprintf(stderr, "stalled open interrupted after %.2f s\n", clock_s() - start);
    start = clock_s();
    for (unsigned i = 0; i < 100; ++i)
        assert(arc_open(argv[1], O_RDONLY, 0, 5) == -1 && errno == EINTR);
    assert(clock_s() - start < .2);
    fprintf(stderr, "100 immediate retries took %.2f ms\n", 1e3 * (clock_s() - start));
    int changed = arc_open(argv[1], O_NONBLOCK | O_RDONLY, 0, 5);
    assert(changed >= 0 && !close(changed));
    assert(!unlink(argv[1]));
    changed = arc_open(argv[1], O_RDONLY, 0, 6);
    assert(changed == -1 && errno == ENOENT);
    assert(!alarm(0));
    int retry = arc_open("/dev/null", O_RDONLY, 0, 5);
    assert(retry >= 0 && !close(retry));
    usleep(4100000);
    assert(arc_open(argv[1], O_RDONLY, 0, 5) == -1 && errno == ENOENT);
    fprintf(stderr, "other flags, other client and recovery after cooldown passed\n");
    return 0;
}
