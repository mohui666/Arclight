// SPDX-License-Identifier: LGPL-2.1-or-later
#pragma once
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <wrl/client.h>
#include <cstdint>
#include <cstdio>
#include <cstring>
using Microsoft::WRL::ComPtr;
#define CHECK(call)                                                                                       \
    do                                                                                                    \
    {                                                                                                     \
        const HRESULT status = (call);                                                                    \
        if (FAILED(status))                                                                               \
        {                                                                                                 \
            std::fprintf(stderr, "Pixels: %s failed 0x%08lx\n", #call, (unsigned long)status);            \
            return 2;                                                                                     \
        }                                                                                                 \
    } while (0)

struct Grid
{
    int width, height;
    unsigned mismatch = 0;

    // Red changes each column, green changes each row, blue alternates in both.
    void compare(const void *data, unsigned pitch, bool bgra)
    {
        for (int y = 0; y < height; y++)
        {
            const auto *p = static_cast<const uint8_t *>(data) + size_t(pitch) * y;
            for (int x = 0; x < width; x++, p += 4)
                if (p[bgra ? 2 : 0] != ((x & 1) * 255) || p[1] != ((y & 1) * 255) ||
                    p[bgra ? 0 : 2] != (((x ^ y) & 1) * 255) || p[3] != 255)
                    mismatch++;
        }
    }

    int report(unsigned api, unsigned feature) const
    {
        std::printf("Pixels: arch=%zu api=%u feature=%x dpi=%u width=%d height=%d pixels=%d mismatch=%u\n",
                    sizeof(void *) * 8, api, feature, GetDpiForSystem(), width, height, width * height,
                    mismatch);
        return mismatch != 0;
    }
};

int legacy(Grid grid);
