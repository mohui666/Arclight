// SPDX-License-Identifier: LGPL-2.1-or-later
// Offline D3D11 readback at the Windows desktop size. No game or Steam account.
// Red and green alternate every column/row, blue is their checkerboard XOR.
#include "pixel_check.h"
#include <d3d11.h>
#include <d3dcompiler.h>

static const char shader[] = R"(
float4 vertex(uint id : SV_VertexID) : SV_Position {
    float2 uv = float2((id << 1) & 2, id & 2);
    return float4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
}
float4 pixel(float4 position : SV_Position) : SV_Target {
    uint x = uint(position.x) & 1;
    uint y = uint(position.y) & 1;
    return float4(x,y,x ^ y,1.0);
}
)";

int main(int argc, char **argv)
{
    SetProcessDPIAware();
    const int width = GetSystemMetrics(SM_CXSCREEN), height = GetSystemMetrics(SM_CYSCREEN);
    if (width < 1 || height < 1 || width > 8192 || height > 8192)
        return 1;
    Grid grid{width, height};
    if (argc == 2 && !std::strcmp(argv[1], "--d3d9"))
        return legacy(grid);
    ComPtr<ID3D11Device> dev;
    ComPtr<ID3D11DeviceContext> ctx;
    D3D_FEATURE_LEVEL feature;
    CHECK(D3D11CreateDevice(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr, 0, nullptr, 0, D3D11_SDK_VERSION,
                            &dev, &feature, &ctx));
    if (feature < D3D_FEATURE_LEVEL_10_0)
    {
        std::fprintf(stderr, "Pixels: shader model 4 is unavailable at feature=%x\n", unsigned(feature));
        return 3;
    }
    ComPtr<ID3DBlob> vs_code, ps_code;
    CHECK(D3DCompile(shader, strlen(shader), nullptr, nullptr, nullptr, "vertex", "vs_4_0", 0, 0, &vs_code,
                     nullptr));
    CHECK(D3DCompile(shader, strlen(shader), nullptr, nullptr, nullptr, "pixel", "ps_4_0", 0, 0, &ps_code,
                     nullptr));
    ComPtr<ID3D11VertexShader> vs;
    ComPtr<ID3D11PixelShader> ps;
    CHECK(dev->CreateVertexShader(vs_code->GetBufferPointer(), vs_code->GetBufferSize(), nullptr, &vs));
    CHECK(dev->CreatePixelShader(ps_code->GetBufferPointer(), ps_code->GetBufferSize(), nullptr, &ps));
    D3D11_TEXTURE2D_DESC desc = {};
    desc.Width = width;
    desc.Height = height;
    desc.MipLevels = desc.ArraySize = desc.SampleDesc.Count = 1;
    desc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    desc.BindFlags = D3D11_BIND_RENDER_TARGET;
    ComPtr<ID3D11Texture2D> image, copy;
    CHECK(dev->CreateTexture2D(&desc, nullptr, &image));
    desc.Usage = D3D11_USAGE_STAGING;
    desc.BindFlags = 0;
    desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ;
    CHECK(dev->CreateTexture2D(&desc, nullptr, &copy));
    ComPtr<ID3D11RenderTargetView> target;
    CHECK(dev->CreateRenderTargetView(image.Get(), nullptr, &target));
    const FLOAT clear[] = {0, 0, 0, 0};
    ctx->ClearRenderTargetView(target.Get(), clear);
    D3D11_VIEWPORT viewport = {0, 0, float(width), float(height), 0, 1};
    ctx->OMSetRenderTargets(1, target.GetAddressOf(), nullptr);
    ctx->RSSetViewports(1, &viewport);
    ctx->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    ctx->VSSetShader(vs.Get(), nullptr, 0);
    ctx->PSSetShader(ps.Get(), nullptr, 0);
    ctx->Draw(3, 0);
    ctx->OMSetRenderTargets(0, nullptr, nullptr);
    ctx->CopyResource(copy.Get(), image.Get());
    D3D11_MAPPED_SUBRESOURCE mapped = {};
    CHECK(ctx->Map(copy.Get(), 0, D3D11_MAP_READ, 0, &mapped));
    grid.compare(mapped.pData, mapped.RowPitch, false);
    ctx->Unmap(copy.Get(), 0);
    return grid.report(11, unsigned(feature));
}
