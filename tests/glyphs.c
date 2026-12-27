/* Offline single-glyph atlas probe: the GDI text fallback chain is not
 * necessarily available to an application requesting outlines by glyph ID. */
#define WIN32_LEAN_AND_MEAN
#define UNICODE
#include <windows.h>
#include <stdint.h>
#include <stdio.h>

static const WCHAR chars[] = L"出现错误重试取消";
enum { N = sizeof(chars)/sizeof(chars[0]) - 1 };

static int distinct(HDC dc, int by_index, const WORD *indices)
{
    MAT2 transform = {{0,1},{0,0},{0,0},{0,1}};
    unsigned char data[16384];
    uint32_t hashes[N] = {0};
    int score = 0;
    for (int i = 0; i < N; ++i) {
        if (by_index && (indices[i] == 0xffff || !indices[i])) continue;
        GLYPHMETRICS gm;
        DWORD size = GetGlyphOutlineW(dc, by_index ? indices[i] : chars[i],
            GGO_GRAY8_BITMAP | (by_index ? GGO_GLYPH_INDEX : 0),
            &gm, sizeof(data), data, &transform);
        if (!size || size == GDI_ERROR || size > sizeof(data)) continue;
        uint32_t hash = 0, ink = 0;
        for (DWORD j = 0; j < size; ++j) {
            hash = 31 * hash + data[j];
            ink |= data[j];
        }
        if (!ink) continue;
        int unique = 1;
        for (int j = 0; j < i; ++j)
            if (hash == hashes[j]) unique = 0;
        hashes[i] = hash;
        score += unique;
    }
    return score;
}

int main(int argc, char **argv)
{
    const WCHAR *families[] = {L"Arial",L"Arial Unicode MS",L"Microsoft YaHei UI",L"PingFang SC",L"SimSun"};
    HDC dc = CreateCompatibleDC(NULL);
    int failures = 0;
    if (!dc) return 2;
    for (unsigned f = 0; f < sizeof(families) / sizeof(*families); f++) {
        for (int height = 14; height <= 28; height *= 2) {
            HFONT font = CreateFontW(-height,0,0,0,FW_NORMAL,0,0,0,DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,CLIP_DEFAULT_PRECIS,ANTIALIASED_QUALITY,DEFAULT_PITCH,families[f]);
            if (!font) return 3;
            HGDIOBJ old = SelectObject(dc,font);
            WORD indices[N];
            if (GetGlyphIndicesW(dc,chars,N,indices,GGI_MARK_NONEXISTING_GLYPHS) != N) return 4;
            int by_char = distinct(dc,0,indices), by_id = distinct(dc,1,indices);
            printf("%-20ls %dpx char=%d index=%d/%d\n",families[f],height,by_char,by_id,N);
            if (argc > 1 && !lstrcmpA(argv[1],"check") && f == 1 &&
                (by_char != N || by_id != N)) failures++;
            SelectObject(dc,old);
            DeleteObject(font);
        }
    }
    DeleteDC(dc);
    return failures ? 1 : 0;
}
