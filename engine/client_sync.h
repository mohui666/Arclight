/* Shared-memory ABI used by arc-ntdll and WineCX. */
#ifndef ARC_CLIENT_SYNC_H
#define ARC_CLIENT_SYNC_H
#include <stdint.h>
struct arc_update { uint32_t status, previous, wake; };
struct arc_snapshot { uint32_t low, high, kind; };
struct arc_attempt { uint32_t status, park; uint64_t wake; };
enum arc_sync_op { ARC_POST = 1, ARC_SET = 2, ARC_RESET = 3, ARC_RELEASE = 4 };
_Static_assert(MSYNC_SEMAPHORE == 1 && MSYNC_AUTO_EVENT == 2 && MSYNC_MANUAL_EVENT == 3 &&
               MSYNC_MUTEX == 4 && MSYNC_AUTO_SERVER == 5 && MSYNC_MANUAL_SERVER == 6,
               "WineCX msync types");
_Static_assert(sizeof(struct event) == 16 && offsetof(struct event,msync_type) == 8 &&
               offsetof(struct event,multiple_waiters) == 12, "WineCX shared slot layout");
_Static_assert(sizeof(struct arc_attempt) == 16 && MAXIMUM_WAIT_OBJECTS == 64, "MSync wait ABI");
extern struct arc_snapshot arc_client_snapshot(const void *);
extern struct arc_update arc_client_update(const void *, uint32_t, uint32_t);
extern struct arc_attempt arc_client_wait(void *const *, uint32_t, int, const void *, uint32_t, uint32_t);
#endif
