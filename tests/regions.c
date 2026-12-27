/* C ABI differential test. Link this exact object twice and compare binary
 * replies. No shared Rust/C struct layout for region internals is assumed. */
#include <assert.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "ntstatus.h"
#include "winternl.h"
#include "request.h"
#include "user.h"

struct thread *current;
unsigned global_error;
void *mem_alloc(size_t n)
{
    void *p = malloc(n);
    assert(p);
    return p;
}
void *memdup(const void *src, size_t n) { return memcpy(mem_alloc(n), src, n); }

static uint32_t state = 0x51a7f3c3;
static int draw(int limit)
{
    state = 1664525 * state + 1013904223;
    return (state >> 9) % limit;
}
static struct rectangle sample(void)
{
    int x = draw(86) - 43, y = draw(68) - 34;
    int w = draw(28), h = draw(24);
    return (struct rectangle){x, y, x + w, y + h};
}
static struct region *shape(void)
{
    struct region *r = create_empty_region(), *tmp = create_empty_region();
    assert(r && tmp);
    int n = draw(11);
    for (int i = 0; i < n; i++)
    {
        struct rectangle rect = sample();
        set_region_rect(tmp, &rect);
        assert(union_region(r, r, tmp) == r);
    }
    free_region(tmp);
    return r;
}

static void emit(const void *data, size_t size) { assert(fwrite(data, 1, size, stdout) == size); }

static void check(struct region *r)
{
    struct rectangle bounds;
    data_size_t bytes = 0;
    global_error = 0;
    assert(!get_region_data(r, 1, &bytes));
    assert(global_error == STATUS_BUFFER_OVERFLOW && bytes >= 16 && bytes % 16 == 0);
    global_error = 0;
    struct rectangle *data = get_region_data(r, bytes, &bytes);
    assert(data && !global_error);
    get_region_extents(r, &bounds);
    emit(&bounds, sizeof(bounds));
    emit(&bytes, sizeof(bytes));
    emit(data, bytes);
    struct region *again = create_region_from_req_data(data, bytes);
    assert(again && is_region_equal(r, again));
    data_size_t reply = 0;
    struct rectangle *second = get_region_data_and_free(again, bytes, &reply);
    assert(second && reply == bytes && !memcmp(second, data, bytes));
    free(second);
    free(data);
    for (int i = 0; i < 12; i++)
    {
        struct rectangle q = sample();
        unsigned char result[2] = {point_in_region(r, q.left, q.top), rect_in_region(r, &q)};
        emit(result, sizeof(result));
    }
}
int main(void)
{
    struct region *(*ops[])(struct region *, const struct region *, const struct region *) = {
        intersect_region, union_region, xor_region, subtract_region};
    struct rectangle invalid[] = {{1, 1, 2, 2}, {2, 1, 5, 2}};
    assert(!create_region_from_req_data(invalid, sizeof(invalid)));
    assert(global_error == STATUS_INVALID_PARAMETER);
    for (int i = 0; i < 2048; i++)
    {
        struct region *left = shape(), *right = shape();
        for (int op = 0; op < 4; op++)
        {
            for (int slot = 0; slot < 3; slot++)
            {
                struct region *all[] = {create_empty_region(), create_empty_region(),
                                        create_empty_region()};
                assert(copy_region(all[0], left) == all[0]);
                assert(copy_region(all[1], right) == all[1]);
                struct region *r = all[slot];
                assert(ops[op](r, all[0], all[1]) == r);
                offset_region(r, i % 31 - 15, 18 - i % 37);
                if (i % 2)
                    scale_region(r, (struct ratio){1, 1}, (struct ratio){2, 1});
                check(r);
                for (int j = 0; j < 3; j++)
                    free_region(all[j]);
            }
        }
        free_region(left);
        free_region(right);
    }
    return fflush(stdout) != 0;
}
