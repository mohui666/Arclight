/* Compare C and Rust selections using the exact same CoreGraphics objects.
 * No mode switches. No dependence on a bottle, user registry or Steam. */
#include "config.h"
#include "macdrv.h"
#include <sys/types.h>
#include <sys/sysctl.h>
#include <time.h>
#include <stdio.h>
#include <stdlib.h>
#include "mac-common.h"

bool retina_enabled;
static CFArrayRef snapshot;
static struct display_mode_descriptor original;
static BOOL use_original;

static struct display_mode_descriptor *create_original_display_mode_descriptor(CGDirectDisplayID display)
{
    return use_original ? &original : NULL;
}
static void free_display_mode_descriptor(struct display_mode_descriptor *desc) {}

static CFArrayRef snapshot_modes(CGDirectDisplayID display, CFDictionaryRef options)
{
    return CFRetain(snapshot);
}
#define CGDisplayCopyAllDisplayModes snapshot_modes
#define copy_display_modes stock_list
#include "mac-stock.h"
#undef copy_display_modes
#include "mac-modes.h"
#undef CGDisplayCopyAllDisplayModes

static void verify(CFArrayRef a, CFArrayRef b)
{
    if (!a || !b || CFArrayGetCount(a) != CFArrayGetCount(b)) abort();
    CFIndex n = CFArrayGetCount(a);
    /* Wine's dictionary iteration order can vary between calls. Resolve
       equivalent sort keys by object identity within the same snapshot. */
    for (CFIndex i = 0; i < n; ++i)
    {
        const void *value = CFArrayGetValueAtIndex(a, i);
        if (mode_compare(value, CFArrayGetValueAtIndex(b, i), NULL)) abort();
        CFIndex j;
        for (j = 0; j < n; ++j)
            if (value == CFArrayGetValueAtIndex(b, j)) break;
        if (j == n) abort();
    }
}

enum { ROUNDS = 21, LOOPS = 8 };
static int compare_time(const void *x, const void *y)
{
    uint64_t a = *(const uint64_t *)x, b = *(const uint64_t *)y;
    return (a > b) - (a < b);
}

static void compare(CGDirectDisplayID display, int allow)
{
    CFArrayRef c = stock_list(display, allow), r = copy_display_modes(display, allow);
    verify(c, r);
    CFIndex n = CFArrayGetCount(c);
    CFRelease(c);
    CFRelease(r);
    if (!use_original) return;

    uint64_t times[2][ROUNDS];
    for (int i = 0; i < ROUNDS; ++i)
        for (int j = 0; j < 2; ++j)
        {
            int side = (i + j) & 1;
            uint64_t start = clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW);
            for (int k = 0; k < LOOPS; k++)
            {
                CFArrayRef list = side ? copy_display_modes(display, allow) : stock_list(display, allow);
                if (!list || CFArrayGetCount(list) != n) abort();
                CFRelease(list);
            }
            times[side][i] = (clock_gettime_nsec_np(CLOCK_MONOTONIC_RAW) - start) / LOOPS;
        }
    for (int i = 0; i < 2; ++i) qsort(times[i], ROUNDS, sizeof(uint64_t), compare_time);
    printf("retina=%d unsupported=%d matched=%ld/%ld C_ns=%llu Rust_ns=%llu speedup=%.2fx\n",
           retina_enabled, allow, n, CFArrayGetCount(snapshot), times[0][ROUNDS/2], times[1][ROUNDS/2],
           (double)times[0][ROUNDS/2] / times[1][ROUNDS/2]);
}

int main(void)
{
    CGDirectDisplayID displays[32];
    uint32_t n;
    /* A sleeping panel is online but inactive. Enumerate its modes without
       waking the user or changing system power settings. */
    if (CGGetOnlineDisplayList(ARRAY_SIZE(displays), displays, &n) || !n)
    {
        fprintf(stderr, "Cannot verify Mac modes: no online displays\n");
        return 1;
    }
    CFDictionaryRef options = CFDictionaryCreate(NULL, (const void **)&kCGDisplayShowDuplicateLowResolutionModes,
                                                 (const void **)&kCFBooleanTrue, 1,
                                                 &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
    for (uint32_t i = 0; i < n; i++)
    {
        CGDisplayModeRef mode = CGDisplayCopyDisplayMode(displays[i]);
        snapshot = CGDisplayCopyAllDisplayModes(displays[i], options);
        if (!mode || !snapshot || !CFArrayGetCount(snapshot))
        {
            fprintf(stderr, "Cannot read mode snapshot for display %u\n", i);
            return 1;
        }
        original.width = CGDisplayModeGetWidth(mode);
        original.height = CGDisplayModeGetHeight(mode);
        original.pixel_width = CGDisplayModeGetPixelWidth(mode);
        original.pixel_height = CGDisplayModeGetPixelHeight(mode);
        original.io_flags = CGDisplayModeGetIOFlags(mode);
        original.refresh = CGDisplayModeGetRefreshRate(mode);
        if (!original.refresh) original.refresh = 60;
        original.pixel_encoding = CGDisplayModeCopyPixelEncoding(mode);
        if (!original.pixel_encoding)
        {
            fprintf(stderr, "No pixel encoding for display %u\n", i);
            return 1;
        }
        for (int mask = 0; mask < 8; ++mask)
        {
            use_original = !!(mask & 4);
            retina_enabled = !!(mask & 2);
            compare(displays[i], mask & 1);
        }
        CFRelease(original.pixel_encoding);
        CFRelease(snapshot);
        CGDisplayModeRelease(mode);
    }
    CFRelease(options);
    return 0;
}
