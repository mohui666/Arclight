/* SPDX-License-Identifier: LGPL-2.1-or-later
 * The reply buffer must be allocated by Wine so the C caller can free it. */
#include <stdlib.h>
#include "ntstatus.h"
#include "winternl.h"
#include "request.h"
#include "user.h"

C_ASSERT(sizeof(struct rectangle) == 16);
C_ASSERT(sizeof(data_size_t) == 4);
#ifdef ARC_WINE_ARM
extern void arc_scale_region_dpi(struct region *, unsigned int, unsigned int);
void scale_region(struct region *r, unsigned int from, unsigned int to)
{
    arc_scale_region_dpi(r, from, to);
}
#else
C_ASSERT(sizeof(struct ratio) == 4);
extern void arc_scale_region_ratio(struct region *, struct ratio, struct ratio);
void scale_region(struct region *r, struct ratio from, struct ratio to)
{
    arc_scale_region_ratio(r, from, to);
}
#endif
void arc_set_error(unsigned int error) { set_error(error); }
extern const struct rectangle *arc_region_data(const struct region *, size_t *);

struct rectangle *get_region_data(const struct region *r, data_size_t limit, data_size_t *total)
{
    static const struct rectangle zero = {0};
    size_t count;
    const struct rectangle *data = arc_region_data(r, &count);
    if (!count) { data = &zero; count = 1; }
    if (count > UINT32_MAX / sizeof(*data)) { *total = 0; set_error(STATUS_NO_MEMORY); return NULL; }
    *total = count * sizeof(*data);
    if (limit < *total) { set_error(STATUS_BUFFER_OVERFLOW); return NULL; }
    return memdup(data, *total);
}
struct rectangle *get_region_data_and_free(struct region *r, data_size_t limit, data_size_t *total)
{
    struct rectangle *ret = get_region_data(r, limit, total);
    free_region(r);
    return ret;
}
