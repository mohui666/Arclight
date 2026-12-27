/* Spawn the exact packaged ArcWindow.exe against a disposable 32/64 bit
 * fixture. The second process uses the public Win32 API, like a real game.
 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdio.h>
#include <stdint.h>
#include <assert.h>

static int helper(const wchar_t *path, const wchar_t *args) {
    wchar_t cmd[4096];
    STARTUPINFOW si={0};
    PROCESS_INFORMATION pi={0};
    DWORD code=1;
    si.cb=sizeof(si);
    int len=swprintf(cmd,4096,L"\"%ls\" %lu %ls",path,GetCurrentProcessId(),args);
    assert(len>0 && len<4096);
    assert(CreateProcessW(path,cmd,NULL,NULL,FALSE,0,NULL,NULL,&si,&pi));
    for(;;) {
        DWORD rc=MsgWaitForMultipleObjects(1,&pi.hProcess,FALSE,6000,QS_ALLINPUT);
        if(rc==WAIT_OBJECT_0) break;
        assert(rc==WAIT_OBJECT_0+1);
        MSG msg;
        while(PeekMessageW(&msg,NULL,0,0,PM_REMOVE)) {
            TranslateMessage(&msg); DispatchMessageW(&msg);
        }
    }
    assert(GetExitCodeProcess(pi.hProcess,&code));
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    return code;
}
static void check_rect(HWND hwnd,int width,int height) {
    RECT rect;
    assert(GetClientRect(hwnd,&rect));
    if(rect.right!=width || rect.bottom!=height) {
        fprintf(stderr,"Expected %d x %d but saw %ld x %ld\n",width,height,rect.right,rect.bottom);
        exit(1);
    }
}
int wmain(int argc,wchar_t **argv) {
    assert(argc==2);
    assert(SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2));
    WNDCLASSW wc={0};
    wc.lpfnWndProc=DefWindowProcW;
    wc.hInstance=GetModuleHandleW(NULL);
    wc.lpszClassName=L"UnityWndClass";
    assert(RegisterClassW(&wc));
    DWORD style=WS_OVERLAPPEDWINDOW;
    RECT rect={0,0,960,540};
    assert(AdjustWindowRectExForDpi(&rect,style,FALSE,0,GetDpiForSystem()));
    HWND hwnd=CreateWindowExW(0,wc.lpszClassName,L"Arclight · Window test",style,80,80,rect.right-rect.left,
        rect.bottom-rect.top,NULL,NULL,wc.hInstance,NULL);
    assert(hwnd);
    assert(helper(argv[1],L"")==3); /* hidden */
    ShowWindow(hwnd,SW_SHOWNOACTIVATE);
    check_rect(hwnd,960,540);
    assert(helper(argv[1],L"")==0);
    assert(helper(argv[1],L"0 0")==4);
    assert(helper(argv[1],L"16384 16384")==6);
    check_rect(hwnd,960,540);
    assert(helper(argv[1],L"1280 720 1")==0);
    check_rect(hwnd,1280,720);
    assert(helper(argv[1],L"960 540")==0);
    check_rect(hwnd,960,540);
    DestroyWindow(hwnd);
    hwnd=CreateWindowExW(0,wc.lpszClassName,L"Arclight · Borderless",WS_POPUP,80,80,960,540,NULL,NULL,wc.hInstance,NULL);
    assert(hwnd);
    ShowWindow(hwnd,SW_SHOWNOACTIVATE);
    assert(helper(argv[1],L"1280 720")==4);
    check_rect(hwnd,960,540);
    DestroyWindow(hwnd);
    printf("Window %d-bit: hidden, bounds, delayed, live, borderless · passed\n",(int)(8*sizeof(void*)));
    return 0;
}
