/* SPDX-License-Identifier: LGPL-2.1-or-later
 * Exercise native Wine protocol types at the Rust ABI boundary. */
#include <assert.h>
#include <stdint.h>
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
#include "ntstatus.h"
#include "winternl.h"
#include "request.h"
#include "user.h"
#include "display.h"
#include "display-stock.h"

void arc_set_error(unsigned int status) { fprintf(stderr,"Unexpected NTSTATUS %#x\n",status); abort(); }
static unsigned state = 0xb0111e5;
static int draw(int limit)
{
    state = 1664525 * state + 1013904223;
    return (state >> 8) % limit;
}
static struct rectangle random_rect(void)
{
    int x = draw(16000) - 8000, y = draw(12000) - 6000;
    return (struct rectangle){x, y, x + 1 + draw(5000), y + 1 + draw(3500)};
}
int main(void)
{
    struct monitor_info monitors[10];
    struct winstation station = {0};
    station.monitors = monitors;
    for (int trial = 0; trial < 50000; trial++)
    {
        station.monitor_count = draw(11);
        for (unsigned i = 0; i < station.monitor_count; i++)
        {
            monitors[i] = (struct monitor_info){ .raw=random_rect(), .virt=random_rect(),
                .flags=draw(8), .dpi={192,1}, .raw_dpi={192,1} };
        }
        struct rectangle query = random_rect();
        for (int raw = 0; raw <= 1; raw++)
        {
            struct rectangle c = monitors_get_union_rect(&station, raw);
            struct rectangle rust = arc_monitor_bounds(monitors,station.monitor_count,raw);
            assert(!memcmp(&c,&rust,sizeof(c)));
            const struct monitor_info *picked = get_monitor_from_rect(&station,&query,raw);
            unsigned index = arc_monitor_for_rect(monitors,station.monitor_count,query,raw);
            assert(index == (picked ? (unsigned)(picked - monitors) : UINT32_MAX));
        }
    }
    struct ratio from = {96,1}, to = {192,1}, other = {192,2};
    assert(!arc_same_dpi(to,other) && arc_same_dpi(from,other));
    struct arc_point p = arc_scale_point((struct arc_point){-100,100},from,to);
    struct rectangle q = arc_scale_rect((struct rectangle){-100,-40,220,160},from,to);
    assert(p.x == -200 && p.y == 200 && q.left == -200 && q.top == -80 && q.right == 440 && q.bottom == 320);
    printf("Negative coordinate, 96 to 192 DPI: stock %d, Rust %d\n",scale_dpi(-100,from,to),p.x);
    struct rectangle left = {-2560,-100,0,1340};
    p = arc_raw_to_virtual((struct arc_point){-100,-20},left,left);
    assert(p.x == -100 && p.y == -20);
    puts("100,000 monitor queries and 100,000 desktop bounds identical, signed coordinate checks passed");
    return 0;
}
