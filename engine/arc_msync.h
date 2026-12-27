/* Auxiliary declarations for the server's Mach pump. */
#ifndef ARCLIGHT_MSYNC_BRIDGE_H
#define ARCLIGHT_MSYNC_BRIDGE_H
struct arc_waiters;
extern struct arc_waiters *arc_waiters_create(void);
extern int arc_waiter_park(struct arc_waiters *, unsigned int, unsigned int, const void *);
extern void arc_waiter_cancel(struct arc_waiters *, unsigned int, unsigned int);
extern unsigned int arc_waiter_wake(struct arc_waiters *, unsigned int);
extern unsigned int arc_server_event(const void *, int);
extern int arc_server_abandon(const void *, unsigned int);
extern void *arc_get_page(unsigned int);
extern void *arc_publish_page(unsigned int, void *);
_Static_assert(MSYNC_SEMAPHORE == 1 && MSYNC_AUTO_EVENT == 2 && MSYNC_MANUAL_EVENT == 3 &&
               MSYNC_MUTEX == 4 && MSYNC_AUTO_SERVER == 5 && MSYNC_MANUAL_SERVER == 6,
               "MSync shared type ABI");
#endif
