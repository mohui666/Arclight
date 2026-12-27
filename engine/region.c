/* SPDX-License-Identifier: LGPL-2.1-or-later
 * The reply buffer must be allocated by Wine so the C caller can free it. */
#include <stdlib.h>
#include "ntstatus.h"
#include "winternl.h"
#include "request.h"
#include "user.h"

C_ASSERT(sizeof(struct rectangle) == 16);
C_ASSERT(sizeof(struct ratio) == 4);
C_ASSERT(sizeof(data_size_t) == 4);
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
