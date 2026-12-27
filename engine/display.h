/* SPDX-License-Identifier: LGPL-2.1-or-later
 * Wire types are declared by WineCX server_protocol.h. */
#ifndef ARCLIGHT_DISPLAY_H
#define ARCLIGHT_DISPLAY_H
#include <stddef.h>

struct arc_point { int x, y; };
C_ASSERT(sizeof(struct arc_point) == 8);
C_ASSERT(sizeof(struct rectangle) == 16);
C_ASSERT(offsetof(struct monitor_info, flags) == 32);
#ifdef ARC_WINE_ARM
C_ASSERT(sizeof(struct ratio) == 8);
C_ASSERT(sizeof(struct monitor_info) == 48);
C_ASSERT(offsetof(struct monitor_info, dpi) == 36);
C_ASSERT(offsetof(struct monitor_info, scale) == 40);
extern struct arc_point arc_dpi_point(struct arc_point, unsigned int, unsigned int);
extern struct rectangle arc_dpi_rect(struct rectangle, unsigned int, unsigned int);
#else
C_ASSERT(sizeof(struct ratio) == 4);
C_ASSERT(sizeof(struct monitor_info) == 44);
C_ASSERT(offsetof(struct monitor_info, raw_dpi) == 40);
#endif
C_ASSERT(MONITOR_FLAG_CLONE == 0x02 && MONITOR_FLAG_INACTIVE == 0x04);

extern struct rectangle arc_monitor_bounds(const struct monitor_info *, unsigned int, int);
extern unsigned int arc_monitor_for_rect(const struct monitor_info *, unsigned int, struct rectangle, int);
extern struct arc_point arc_raw_to_virtual(struct arc_point, struct rectangle, struct rectangle);
#ifndef ARC_WINE_ARM
extern struct arc_point arc_scale_point(struct arc_point, struct ratio, struct ratio);
extern struct rectangle arc_scale_rect(struct rectangle, struct ratio, struct ratio);

static inline int arc_same_dpi(struct ratio from, struct ratio to)
{
    return from.den && to.den && from.num && to.num &&
           (unsigned int)from.num * to.den == (unsigned int)to.num * from.den;
}
#endif
#endif
