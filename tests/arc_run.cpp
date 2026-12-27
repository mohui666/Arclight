// SPDX-License-Identifier: LGPL-2.1-or-later
// A genuine Windows D3D11 executable, separate from the Mac launcher.
// Uses a dynamic triangle stream to stress swapchain, input and window handling.
#define WIN32_LEAN_AND_MEAN
#define NOMINMAX
#include <windows.h>
#include <xinput.h>
#include <d3d11.h>
#include <d3dcompiler.h>
#include <wrl/client.h>
#include <algorithm>
#include <array>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <vector>
#include "replay.hpp"
using Microsoft::WRL::ComPtr;
using std::max;
using std::min;
constexpr int W = 1792, H = 1008;
constexpr float PI = 3.14159265f;
struct P
{
    float x, y;
};
struct V
{
    float x, y, r, g, b;
};
static std::vector<V> vertices;
static bool go = true, pauseGame = false;
static int hits = 0, charge = 3, rounds = 0;
static float t = 0, x = 0, v = 0, flash = 0, run = 0;
static const unsigned aqua = 0x60fff0, pink = 0xff477e, ivory = 0xfff5de;
static V vertex(P p, unsigned c, float dim = 1)
{
    return {p.x / 800 - 1, 1 - p.y / 450, ((c >> 16) & 255) * dim / 255, ((c >> 8) & 255) * dim / 255,
            (c & 255) * dim / 255};
}
static void tri(P a, P b, P c, unsigned col, float f = 1)
{
    vertices.insert(vertices.end(), {vertex(a, col, f), vertex(b, col, f), vertex(c, col, f)});
}
static void quad(P a, P b, P c, P d, unsigned col, float f = 1)
{
    tri(a, b, c, col, f);
    tri(a, c, d, col, f);
}
static void band(float top, float bottom, unsigned a, unsigned b)
{
    V p = vertex({0, top}, a), q = vertex({1600, top}, a), r = vertex({1600, bottom}, b),
      s = vertex({0, bottom}, b);
    vertices.insert(vertices.end(), {p, q, r, p, r, s});
}
static void rect(float l, float u, float w, float h, unsigned c, float f = 1)
{
    quad({l, u}, {l + w, u}, {l + w, u + h}, {l, u + h}, c, f);
}
static void line(P a, P b, float w, unsigned c, float f = 1)
{
    float dx = b.x - a.x, dy = b.y - a.y, s = w / max(.01f, std::hypot(dx, dy));
    dx *= s;
    dy *= s;
    quad({a.x - dy, a.y + dx}, {b.x - dy, b.y + dx}, {b.x + dy, b.y - dx}, {a.x + dy, a.y - dx}, c, f);
}
static int lane(int i)
{
    static const int map[] = {0, -1, 1, 0, 1, -1, 0, -1, 0, 1, 0, -1, 1, 1, 0, -1};
    return map[i % 16];
}
static void restart()
{
    run = x = t = v = flash = 0;
    charge = 3;
    hits = rounds = 0;
    pauseGame = false;
}

static float controller()
{
    static DWORD user = XUSER_MAX_COUNT;
    static WORD previous = 0;
    static ULONGLONG retry = 0;
    XINPUT_STATE input{};
    if (user == XUSER_MAX_COUNT)
    {
        if (GetTickCount64() < retry) return 0;
        retry = GetTickCount64() + 2500;
        for (DWORD i = 0; i < XUSER_MAX_COUNT; ++i)
            if (XInputGetState(i, &input) == ERROR_SUCCESS) { user = i; break; }
        if (user == XUSER_MAX_COUNT) return 0;
    }
    else if (XInputGetState(user, &input) != ERROR_SUCCESS)
    {
        previous = 0;
        user = XUSER_MAX_COUNT;
        return 0;
    }
    const auto &pad = input.Gamepad;
    WORD pressed = pad.wButtons & ~previous;
    previous = pad.wButtons;
    if (pressed & XINPUT_GAMEPAD_START) pauseGame = !pauseGame;
    if (pressed & XINPUT_GAMEPAD_Y) restart();
    if (pad.wButtons & XINPUT_GAMEPAD_DPAD_LEFT) return -1;
    if (pad.wButtons & XINPUT_GAMEPAD_DPAD_RIGHT) return 1;
    constexpr float dead = XINPUT_GAMEPAD_LEFT_THUMB_DEADZONE;
    const float axis = float(pad.sThumbLX);
    return std::copysign(std::clamp((std::abs(axis) - dead) / (32767.f - dead), 0.f, 1.f), axis);
}

static void tick(float dt, bool demo)
{
    float dir = 0;
    if (!demo && GetForegroundWindow() == GetActiveWindow())
    {
        dir = (GetAsyncKeyState(VK_RIGHT) < 0 || GetAsyncKeyState('D') < 0) -
              (GetAsyncKeyState(VK_LEFT) < 0 || GetAsyncKeyState('A') < 0);
        dir = std::clamp(dir + controller(), -1.f, 1.f);
    }
    if (pauseGame || !charge) return;
    t += dt;
    flash = max(0.f, flash - dt);
    if (demo)
    {
        v = std::clamp((lane(rounds) - x) * 5.f, -3.5f, 3.5f);
    }
    else
    {
        v += dt * (dir * 15 - v * 6);
    }
    x = std::clamp(x + dt * v, -1.32f, 1.32f);
    run += dt * min(1.25f, .55f + rounds * .015f);
    if (run >= 1)
    {
        run -= 1;
        if (std::abs(x - lane(rounds)) < .5f)
            ++hits;
        else
        {
            --charge;
            flash = .22f;
        }
        ++rounds;
    }
}
static float curve(float z) { return 800 - 74 * x + sin(t * .53f + z * .026f) * (1 - 5 / z) * 205; }
static P world(float u, float y, float z) { return {curve(z) + u * 795 / z, 367 + (2.4f - y) * 795 / z}; }
static void scene()
{
    vertices.clear();
    band(0, 245, 0x090d27, 0x523369);
    band(245, 397, 0x523369, 0xff876d);
    for (int i = 0; i < 154; ++i)
    {
        float sx = fmod(i * 641.8f + 1600 - 42 * x, 1600.f), sy = fmod(i * 87.3f, 282.f);
        float a = .6f + .38f * std::sin(t * 1.8f + i * 2);
        rect(sx, sy, i % 3 + 1, i % 3 + 1, 0xffffff, a);
        if (i % 15 == 1)
        {
            rect(sx - 4, sy, 10, 1, ivory, a);
            rect(sx, sy - 4, 1, 10, ivory, a);
        }
    }
    for (int i = 0; i < 132; ++i)
    {
        float y = i * 2 - 132, w = std::sqrt(132 * 132 - y * y);
        if (i > 58 && i % 9 < i / 33)
            continue;
        rect(815 - w - x * 22, 78 + 2 * i, 2 * w, 2.1f, 0xffe194 - i * 0x100);
    }
    for (int layer = 0; layer < 3; layer++)
    {
        float speed = 10 + layer * 20;
        auto ridge = [&](int j) -> P
        {
            float sx = j * 62 - speed * x;
            return {sx, 225 + 55.f * layer + 44 * std::sin(j * 2.33f + layer) +
                            95 * max(0.f, 1 - std::abs(sx - 800) / 560)};
        };
        for (int i = -2; i < 30; i++)
        {
            P a = ridge(i), b = ridge(i + 1);
            quad(a, b, {b.x, 430}, {a.x, 430}, layer == 0 ? 0x7f456e : layer == 1 ? 0x472b58 : 0x221d41);
            tri(a, b, {a.x - 45, 411}, layer == 0 ? 0x9e5570 : layer == 1 ? 0x643354 : 0x312247);
        }
    }
    band(385, 900, 0x321b46, 0x080c21);
    for (int i = -11; i <= 11; ++i)
        line(world(i, 0, 3), world(i, 0, 115), .85f, 0x533273);
    for (int i = 0; i < 30; i++)
    {
        float z = 3 + std::fmod(i * 3.f + 3000 - t * 10, 90.f);
        float y = world(0, 0, z).y;
        rect(0, y, 1600, 1 + 9 / z, 0x64337b);
    }
    float offset = std::fmod(t * 11, 1.f);
    for (int i = 102; i >= 2; --i)
    {
        float z = i - offset;
        auto tile = [&](float a, float b, unsigned color)
        { quad(world(a, 0, z), world(b, 0, z), world(b, 0, z + 1), world(a, 0, z + 1), color); };
        tile(-1.75f, 1.75f, 0x13132e);
        for (float k : {1.f, -1.f})
        {
            tile(k * 1.7f, k * 1.86f, i % 3 == 1 ? 0x532957 : 0xb13b83);
            tile(k * 1.68f, k * 1.72f, 0xff84ba);
            tile(k * .494f, k * .506f, 0x504577);
            if (i % 5 == 0)
            {
                P base = world(k * 2, 0, z), top = world(k * 2, .53f, z);
                line(base, top, 8 / z, 0x0f1022);
                line(top, world(k * 2, .37f, z), 6 / z, aqua);
            }
        }
        if (i % 2 == 0)
            line(world(-1.68f, 0, z), world(1.68f, 0, z), 1.f, 0x342859);
    }
    for (int i = 6; i >= 0; --i)
    {
        float z = 5 + (i + 1 - run) * 18, l = lane(rounds + i), a = std::clamp(20 / z, .38f, 1.f);
        for (int k = -1; k <= 1; ++k)
        {
            unsigned c = l == k ? aqua : pink;
            P b = world(k - .44f, 0, z), e = world(k + .44f, 0, z);
            if (k == l)
            {
                line(b, e, 12 / z, aqua, a);
                float bob = .55f + .05f * std::sin(3 * t + i);
                P m = world(k, bob + .25f, z), n = world(k, bob - .25f, z), r = world(k + .16f, bob, z),
                  q = world(k - .16f, bob, z);
                tri(m, q, n, 0x13aaaf, a);
                tri(m, r, n, c, a);
                line(m, q, 5 / z, ivory, a);
            }
            else
            {
                P u = world(k - .44f, .65f, z), w = world(k + .44f, .65f, z);
                quad(u, w, e, b, 0x471934, a);
                line(u, w, 13 / z, c, a);
                line(b, e, 7 / z, c, a);
                for (int j = 0; j < 4; j++)
                    line(world(k - .41f + .21f * j, .08f, z), world(k - .27f + .21f * j, .56f, z), 22 / z,
                         0xb12c5d, a);
            }
        }
    }
    float px = world(x, 0, 5).x, py = 698 + 5 * std::sin(5 * t);
    auto ship = [&](float dx, float dy) -> P { return {px + dx, py + dy + dx * v * .095f}; };
    tri(ship(-99, 68), ship(99, 68), ship(0, 15), 0x080922);
    for (float k : {-1.f, 1.f})
    {
        tri(ship(k * 47, 21), ship(k * 67, 19), ship(k * 75, 102 + 20 * std::sin(t * 23)), 0x28a6ce);
        tri(ship(k * 52, 21), ship(k * 62, 19), ship(k * 67, 68), 0xd5ffff);
        tri(ship(0, -62), ship(k * 89, 24), ship(0, 16), k > 0 ? 0x83a8d8 : 0xf0e7ff);
        tri(ship(0, 16), ship(k * 89, 24), ship(k * 30, 36), 0x2e3166);
        tri(ship(0, -37), ship(k * 23, 8), ship(0, 17), k > 0 ? 0x121631 : 0x364777);
        line(ship(k * 41, 26), ship(k * 67, 28), 3.2f, aqua);
        line(ship(k * 87, 24), ship(k * 71, -3), 2.1f, 0xff5466);
    }
    for (int i = 0; i < 3; i++)
        rect(50 + i * 50, 50, 42, 9, i < charge ? aqua : 0x502b50);
    for (int i = 0; i < 20; i++)
        rect(1150 + i * 20, 50, 14, 9, i < hits % 21 ? ivory : 0x494562);
    rect(603, 841, 394, 4, 0x363453);
    rect(603, 841, 394 * run, 4, aqua);
    if (flash > 0)
    {
        rect(0, 0, 1600, 10, pink);
        rect(0, 890, 1600, 10, pink);
    }
    if (!charge || pauseGame)
    {
        rect(720, 385, 160, 130, 0x15172f);
        if (!charge)
        {
            line({773, 423}, {827, 477}, 7, pink);
            line({773, 477}, {827, 423}, 7, pink);
        }
        else
        {
            rect(776, 420, 16, 60, ivory);
            rect(808, 420, 16, 60, ivory);
        }
    }
}
static LRESULT CALLBACK proc(HWND h, UINT m, WPARAM w, LPARAM l)
{
    if (m == WM_CLOSE || (m == WM_KEYDOWN && w == VK_ESCAPE))
    {
        go = false;
        return 0;
    }
    if (m == WM_KEYDOWN && !(l & (1 << 30)))
    {
        if (w == VK_SPACE)
            pauseGame = !pauseGame;
        if (w == 'R') restart();
    }
    if (m == WM_DESTROY)
        go = false;
    return DefWindowProcW(h, m, w, l);
}
#define REQUIRE(call)                                                                                      \
    do                                                                                                     \
    {                                                                                                      \
        HRESULT result = (call);                                                                           \
        if (FAILED(result))                                                                                \
        {                                                                                                  \
            std::fprintf(stderr, "ArcRun line %d HRESULT %08lx\n", __LINE__, (unsigned long)result);       \
            return 2;                                                                                      \
        }                                                                                                  \
    } while (0)
int main(int argc, char **argv)
{
    int limit = argc > 1 ? std::atoi(argv[1]) : 0;
    bool raw = argc > 3 && !std::strcmp(argv[3], "--samples");
    bool cpu = argc > 2 && !std::strcmp(argv[2], "--cpu");
    bool offscreen = argc > 2 && !std::strcmp(argv[2], "--offscreen");
    bool present = argc > 2 && !std::strcmp(argv[2], "--present");
    bool replaying = present || offscreen;
    if ((replaying || cpu) && (limit < 60 || limit > 120000)) return 5;
    if (cpu) return replay::cpu(limit, raw);
    replay::Scene simulation;
    replay::Meter meter(present ? "present" : "offscreen", replaying ? limit : 0);
    SetProcessDPIAware();
    HINSTANCE inst = GetModuleHandleW(nullptr);
    WNDCLASSW wc = {};
    wc.hInstance = inst;
    wc.lpfnWndProc = proc;
    wc.lpszClassName = L"ArclightRun";
    wc.hCursor = LoadCursor(nullptr, IDC_ARROW);
    if (!RegisterClassW(&wc))
        return 1;
    DWORD style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    RECT rc = {0, 0, W, H};
    AdjustWindowRect(&rc, style, FALSE);
    HWND win = offscreen ? nullptr : CreateWindowW(wc.lpszClassName, L"Arc Run   /   D3D11", style,
                             (GetSystemMetrics(SM_CXSCREEN) - W) / 2,
                             max(32, (GetSystemMetrics(SM_CYSCREEN) - H) / 2), rc.right - rc.left,
                             rc.bottom - rc.top, nullptr, nullptr, inst, nullptr);
    if (!offscreen && !win)
        return 1;
    DXGI_SWAP_CHAIN_DESC d = {};
    d.BufferCount = 2;
    d.BufferDesc.Width = W;
    d.BufferDesc.Height = H;
    d.BufferDesc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    d.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    d.OutputWindow = win;
    d.SampleDesc.Count = 1;
    d.Windowed = TRUE;
    ComPtr<ID3D11Device> dev;
    ComPtr<ID3D11DeviceContext> ctx;
    ComPtr<IDXGISwapChain> swap;
    D3D_FEATURE_LEVEL level;
    ComPtr<ID3D11Texture2D> target, staging, fence;
    if (offscreen) {
        REQUIRE(D3D11CreateDevice(nullptr,D3D_DRIVER_TYPE_HARDWARE,nullptr,0,nullptr,0,
                                  D3D11_SDK_VERSION,&dev,&level,&ctx));
        D3D11_TEXTURE2D_DESC desc{};
        desc.ArraySize=desc.MipLevels=desc.SampleDesc.Count=1;
        desc.Width=W; desc.Height=H; desc.Format=d.BufferDesc.Format;
        desc.BindFlags=D3D11_BIND_RENDER_TARGET;
        REQUIRE(dev->CreateTexture2D(&desc,nullptr,&target));
    } else {
        REQUIRE(D3D11CreateDeviceAndSwapChain(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr, 0, nullptr, 0,
                                              D3D11_SDK_VERSION, &d, &swap, &dev, &level, &ctx));
        REQUIRE(swap->GetBuffer(0, IID_PPV_ARGS(&target)));
    }
    if (replaying) {
        D3D11_TEXTURE2D_DESC desc{};
        target->GetDesc(&desc);
        desc.BindFlags=desc.MiscFlags=0;
        desc.Usage=D3D11_USAGE_STAGING;
        desc.CPUAccessFlags=D3D11_CPU_ACCESS_READ;
        REQUIRE(dev->CreateTexture2D(&desc,nullptr,&staging));
        desc.Width=desc.Height=1;
        REQUIRE(dev->CreateTexture2D(&desc,nullptr,&fence));
    }
    ComPtr<ID3D11RenderTargetView> view;
    REQUIRE(dev->CreateRenderTargetView(target.Get(), nullptr, &view));
    const char *hlsl = "struct O{float4 position:SV_POSITION;float3 color:COLOR;};O vs(float2 "
                       "p:POSITION,float3 c:COLOR){O o;o.position=float4(p,0,1);o.color=c;return o;}float4 "
                       "ps(O o):SV_TARGET{return float4(o.color,1);}";
    ComPtr<ID3DBlob> a, b;
    ComPtr<ID3D11VertexShader> vs;
    ComPtr<ID3D11PixelShader> ps;
    REQUIRE(D3DCompile(hlsl, strlen(hlsl), nullptr, nullptr, nullptr, "vs", "vs_4_0", 0, 0, &a, nullptr));
    REQUIRE(D3DCompile(hlsl, strlen(hlsl), nullptr, nullptr, nullptr, "ps", "ps_4_0", 0, 0, &b, nullptr));
    REQUIRE(dev->CreateVertexShader(a->GetBufferPointer(), a->GetBufferSize(), nullptr, &vs));
    REQUIRE(dev->CreatePixelShader(b->GetBufferPointer(), b->GetBufferSize(), nullptr, &ps));
    D3D11_INPUT_ELEMENT_DESC attr[] = {
        {"POSITION", 0, DXGI_FORMAT_R32G32_FLOAT, 0, 0, D3D11_INPUT_PER_VERTEX_DATA, 0},
        {"COLOR", 0, DXGI_FORMAT_R32G32B32_FLOAT, 0, 8, D3D11_INPUT_PER_VERTEX_DATA, 0}};
    ComPtr<ID3D11InputLayout> layout;
    REQUIRE(dev->CreateInputLayout(attr, 2, a->GetBufferPointer(), a->GetBufferSize(), &layout));
    ComPtr<ID3D11Buffer> vb;
    D3D11_BUFFER_DESC bdesc = {};
    bdesc.ByteWidth = sizeof(V) * 32768;
    bdesc.BindFlags = D3D11_BIND_VERTEX_BUFFER;
    bdesc.Usage = D3D11_USAGE_DYNAMIC;
    bdesc.CPUAccessFlags = D3D11_CPU_ACCESS_WRITE;
    REQUIRE(dev->CreateBuffer(&bdesc, nullptr, &vb));
    D3D11_RASTERIZER_DESC rs = {};
    rs.CullMode = D3D11_CULL_NONE;
    rs.FillMode = D3D11_FILL_SOLID;
    rs.DepthClipEnable = TRUE;
    ComPtr<ID3D11RasterizerState> raster;
    REQUIRE(dev->CreateRasterizerState(&rs, &raster));
    D3D11_VIEWPORT viewport = {0, 0, W, H, 0, 1};
    UINT stride = sizeof(V), offset = 0;
    ctx->OMSetRenderTargets(1, view.GetAddressOf(), nullptr);
    ctx->RSSetState(raster.Get());
    ctx->RSSetViewports(1, &viewport);
    ctx->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    ctx->IASetInputLayout(layout.Get());
    ctx->IASetVertexBuffers(0, 1, vb.GetAddressOf(), &stride, &offset);
    ctx->VSSetShader(vs.Get(), nullptr, 0);
    ctx->PSSetShader(ps.Get(), nullptr, 0);
    if (win) {
        ShowWindow(win, SW_SHOW);
        UpdateWindow(win);
    }
    if (replaying) simulation.start();
    LARGE_INTEGER freq, last, now;
    QueryPerformanceFrequency(&freq);
    QueryPerformanceCounter(&last);
    auto begin = last;
    int frames = 0, partial = 0;
    float elapsed = 0;
    while (go)
    {
        MSG m;
        while (PeekMessageW(&m, nullptr, 0, 0, PM_REMOVE))
        {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        if (!go)
            break;
        QueryPerformanceCounter(&now);
        float dt = float(now.QuadPart - last.QuadPart) / freq.QuadPart;
        last = now;
        if (limit > 0 && charge == 0)
        {
            charge = 3;
            hits = 0;
        }
        if (replaying) {
            pauseGame=false;
            simulation.step(frames);
        }
        tick(replaying ? 1.f/60 : min(.05f, dt), limit > 0);
        scene();
        if (replaying) {
            for (size_t i=0;i<simulation.actors.size();i+=16) {
                const Actor &particle=simulation.actors[i];
                rect(float(particle.projected & 65535),float(particle.projected >> 16),
                     2,2,particle.tint,.5f);
            }
            simulation.vertices_hash=replay::fold(simulation.vertices_hash,uint32_t(vertices.size()));
            for (size_t i=0; i<vertices.size(); i+=127) {
                uint32_t word;
                std::memcpy(&word,&vertices[i].x,sizeof(word));
                simulation.vertices_hash=replay::fold(simulation.vertices_hash,word);
            }
        }
        if (vertices.size() * sizeof(V) > bdesc.ByteWidth)
            return 3;
        D3D11_MAPPED_SUBRESOURCE data = {};
        REQUIRE(ctx->Map(vb.Get(), 0, D3D11_MAP_WRITE_DISCARD, 0, &data));
        memcpy(data.pData, vertices.data(), vertices.size() * sizeof(V));
        ctx->Unmap(vb.Get(), 0);
        ctx->Draw((UINT)vertices.size(), 0);
        if (offscreen) {
            // One-pixel readback forces GPU completion on each simulated frame.
            D3D11_BOX box={W/2,H/2,0,W/2+1,H/2+1,1};
            ctx->CopySubresourceRegion(fence.Get(),0,0,0,0,target.Get(),0,&box);
            REQUIRE(ctx->Map(fence.Get(),0,D3D11_MAP_READ,0,&data));
            simulation.pixels_hash=replay::fold(simulation.pixels_hash,*static_cast<uint32_t*>(data.pData));
            ctx->Unmap(fence.Get(),0);
        }
        if (replaying && frames==replay::Warmup-1) {
            // Whole-frame readback outside the measured loop.
            ctx->CopyResource(staging.Get(),target.Get());
            REQUIRE(ctx->Map(staging.Get(),0,D3D11_MAP_READ,0,&data));
            if (!replay::capture(data.pData, data.RowPitch, W, H, vertices)) return 6;
            for (int y=0;y<H;y++) {
                auto row = reinterpret_cast<const uint32_t*>(static_cast<const char*>(data.pData)+data.RowPitch*y);
                for (int i=0;i<W;i++) simulation.pixels_hash=replay::fold(simulation.pixels_hash,row[i]);
            }
            ctx->Unmap(staging.Get(),0);
        }
        if (!offscreen) REQUIRE(swap->Present(present ? 0 : 1, 0));
        if (replaying) {
            meter.mark(frames++);
            if (frames>=limit+replay::Warmup) break;
            continue;
        }
        ++frames;
        ++partial;
        elapsed += dt;
        if (elapsed > .5f)
        {
            wchar_t caption[220];
            swprintf(caption, 220,
                     L"Arc Run   /   D3D11    %d x %d    %.0f FPS     |     %d gates    %d lives     |     "
                     L"A D  steer      SPACE  pause      R  restart      ESC  exit",
                     W, H, partial / elapsed, hits, charge);
            SetWindowTextW(win, caption);
            elapsed = 0;
            partial = 0;
        }
        if (limit > 0 && frames >= limit)
            break;
        if ((pauseGame || !charge) && !limit)
            Sleep(25);
    }
    if (replaying) {
        simulation.finish();
        if (frames!=limit+replay::Warmup) return 4;
        meter.report(simulation,W,H,raw);
        ctx->ClearState();
        if (win) DestroyWindow(win);
        return 0;
    }
    QueryPerformanceCounter(&now);
    std::printf("ArcRun: feature=%04x presented=%d seconds=%.3f gates=%d lives=%d limit=%d backend=%s\n",
                level, frames, double(now.QuadPart - begin.QuadPart) / freq.QuadPart, hits, charge, limit,
                argc > 2 ? argv[2] : "manual");
    ctx->ClearState();
    DestroyWindow(win);
    return 0;
}
