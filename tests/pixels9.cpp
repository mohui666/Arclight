// SPDX-License-Identifier: LGPL-2.1-or-later
// D3D9 fixed-function counterpart for old games. Tile four texels with point
// sampling on a pre-transformed quad and read back the independent render target.
#include "pixel_check.h"
#include <d3d9.h>

int legacy(Grid grid)
{
    ComPtr<IDirect3D9> api;
    api.Attach(Direct3DCreate9(D3D_SDK_VERSION));
    if (!api)
        return 2;
    HWND window = CreateWindowW(L"STATIC", L"Arclight · D3D9", WS_POPUP, 0, 0, 32, 32, nullptr, nullptr,
                                GetModuleHandleW(nullptr), nullptr);
    if (!window)
        return 2;
    D3DPRESENT_PARAMETERS pp = {};
    pp.Windowed = TRUE;
    pp.hDeviceWindow = window;
    pp.SwapEffect = D3DSWAPEFFECT_DISCARD;
    ComPtr<IDirect3DDevice9> dev;
    CHECK(api->CreateDevice(D3DADAPTER_DEFAULT, D3DDEVTYPE_HAL, window, D3DCREATE_SOFTWARE_VERTEXPROCESSING,
                            &pp, &dev));
    const int w = grid.width, h = grid.height;
    ComPtr<IDirect3DSurface9> surface, copy;
    CHECK(dev->CreateRenderTarget(w, h, D3DFMT_A8R8G8B8, D3DMULTISAMPLE_NONE, 0, FALSE, &surface, nullptr));
    CHECK(dev->CreateOffscreenPlainSurface(w, h, D3DFMT_A8R8G8B8, D3DPOOL_SYSTEMMEM, &copy, nullptr));
    ComPtr<IDirect3DTexture9> tile;
    CHECK(dev->CreateTexture(2, 2, 1, 0, D3DFMT_A8R8G8B8, D3DPOOL_MANAGED, &tile, nullptr));
    D3DLOCKED_RECT lock;
    CHECK(tile->LockRect(0, &lock, nullptr, 0));
    const uint32_t colors[4] = {0xff000000, 0xffff00ff, 0xff00ffff, 0xffffff00};
    std::memcpy(lock.pBits, colors, 8);
    std::memcpy(static_cast<uint8_t *>(lock.pBits) + lock.Pitch, colors + 2, 8);
    CHECK(tile->UnlockRect(0));

    struct Vertex
    {
        float x, y, z, rhw, u, v;
    };
    const Vertex quad[] = {{-0.5f, -0.5f, 0, 1, 0, 0},
                           {w - 0.5f, -0.5f, 0, 1, w / 2.f, 0},
                           {-0.5f, h - 0.5f, 0, 1, 0, h / 2.f},
                           {w - 0.5f, h - 0.5f, 0, 1, w / 2.f, h / 2.f}};
    CHECK(dev->SetRenderTarget(0, surface.Get()));
    CHECK(dev->SetRenderState(D3DRS_CULLMODE, D3DCULL_NONE));
    CHECK(dev->SetRenderState(D3DRS_LIGHTING, FALSE));
    CHECK(dev->SetFVF(D3DFVF_XYZRHW | D3DFVF_TEX1));
    CHECK(dev->SetTexture(0, tile.Get()));
    CHECK(dev->SetTextureStageState(0, D3DTSS_COLOROP, D3DTOP_SELECTARG1));
    CHECK(dev->SetTextureStageState(0, D3DTSS_COLORARG1, D3DTA_TEXTURE));
    CHECK(dev->SetSamplerState(0, D3DSAMP_MAGFILTER, D3DTEXF_POINT));
    CHECK(dev->SetSamplerState(0, D3DSAMP_MINFILTER, D3DTEXF_POINT));
    CHECK(dev->Clear(0, nullptr, D3DCLEAR_TARGET, 0, 1, 0));
    CHECK(dev->BeginScene());
    CHECK(dev->DrawPrimitiveUP(D3DPT_TRIANGLESTRIP, 2, quad, sizeof(Vertex)));
    CHECK(dev->EndScene());
    CHECK(dev->GetRenderTargetData(surface.Get(), copy.Get()));
    CHECK(copy->LockRect(&lock, nullptr, D3DLOCK_READONLY));
    grid.compare(lock.pBits, lock.Pitch, true);
    CHECK(copy->UnlockRect());
    return grid.report(9, 0);
}
