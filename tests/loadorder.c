/* SPDX-License-Identifier: LGPL-2.1-or-later
 * Run the unmodified WineCX resolver and the Arclight resolver with identical
 * synthetic registry data, paths and Windows version resources. No real hive.
 */
#include "config.h"
#include <assert.h>
#include <ctype.h>
#include <limits.h>
#include <stdarg.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "ntstatus.h"
#include "windef.h"
#include "winternl.h"
#include "verrsrc.h"
#include "unix_private.h"

extern void add_load_order_override(const WCHAR *);
static int ucase(int c) { return c >= 'a' && c <= 'z' ? c - 'a' + 'A' : c; }
int ntdll_wcsnicmp(const WCHAR *a,const WCHAR *b,int n) {
    for (int i=0;i<n;i++) {
        int v=ucase(a[i])-ucase(b[i]);
        if (v || !a[i]) return v;
    }
    return 0;
}
int ntdll_wcsicmp(const WCHAR *a,const WCHAR *b) { return ntdll_wcsnicmp(a,b,INT_MAX); }
DWORD ntdll_umbstowcs(const char *src,DWORD n,WCHAR *dst,DWORD capacity) {
    DWORD i;
    for(i=0;i<n && i<capacity;i++) dst[i]=(unsigned char)src[i];
    return i;
}
static unsigned string(WCHAR *dest, const char *text) {
    return ntdll_umbstowcs(text,strlen(text)+1,dest,1024)-1;
}
NTSTATUS open_hkcu_key(const char *path,HANDLE *key) {
    *key = (HANDLE)(UINT_PTR)(strstr(path,"AppDefaults")?2:1);
    return 0;
}
NTSTATUS WINAPI NtClose(HANDLE key) {return STATUS_SUCCESS;}
NTSTATUS WINAPI NtOpenKey(PHANDLE key,ACCESS_MASK access,const OBJECT_ATTRIBUTES *attr) {
    *key=(HANDLE)3;
    return 0;
}
NTSTATUS WINAPI NtQueryValueKey(HANDLE key,const UNICODE_STRING *name,KEY_VALUE_INFORMATION_CLASS cls,
                               void *raw,DWORD cap,DWORD *out) {
    KEY_VALUE_PARTIAL_INFORMATION *info=raw;
    char temp[1025];
    DWORD i;
    const char *value=NULL;
    if(name->Length>2048) return STATUS_OBJECT_NAME_NOT_FOUND;
    for(i=0;i<name->Length/2;i++)temp[i]=(char)ucase(name->Buffer[i]);
    temp[i]=0;
    if(!strcmp(temp,"REG") || !strcmp(temp,"DXGI"))
        value=key==(HANDLE)3?"native":"builtin";
    if(key==(HANDLE)1 && !strcmp(temp,"GLOBAL")) value="b,N";
    if(key==(HANDLE)3 && !strcmp(temp,"*PLAN")) value="b,n";
    if(key==(HANDLE)3 && !strcmp(temp,"D:\\BIN\\VERSION")) value="builtin";
    if(!value) return STATUS_OBJECT_NAME_NOT_FOUND;
    *out=offsetof(KEY_VALUE_PARTIAL_INFORMATION,Data)+2*(strlen(value)+1);
    assert(*out<=cap);
    info->Type=REG_SZ; info->DataLength=2*(string((WCHAR *)info->Data,value)+1);
    return 0;
}

static size_t entry(WCHAR *base,const char *key,WORD type,const void *value,WORD units,const WCHAR *child) {
    unsigned size=units*(type?2:1);
    base[1]=units; base[2]=type;
    size_t offset=(3+string(base+3,key)+1+1)&~1;
    if(value) memcpy(base+offset,value,size);
    offset+=(size+3)/4*2;
    if(child) {memcpy(base+offset,child,child[0]);offset+=child[0]/2;}
    assert(offset<1024);
    return base[0]=offset*2;
}
static unsigned resource(WCHAR *out,const char *vendor) {
    WCHAR company[1024]={0},lang[1024]={0},strings[1024]={0},value[1024];
    VS_FIXEDFILEINFO fixed={0};
    fixed.dwSignature=VS_FFI_SIGNATURE;
    entry(company,"CompanyName",1,value,string(value,vendor)+1,NULL);
    entry(lang,"040904b0",1,NULL,0,company);
    entry(strings,"StringFileInfo",1,NULL,0,lang);
    return entry(out,"VS_VERSION_INFO",0,&fixed,sizeof(fixed),strings);
}
int main(void) {
    static const char *paths[]={"","C:","D:\\bin\\","\\??\\D:\\bin\\","Z:/test/game/","\\??\\C:\\windows\\system32\\"};
    static const char *names[]={"dxgi","d3d11","D3D10Core","reg","global","version","ignored","other","plan","Steam.exe","vcruntime140","dinput8"};
    static const char *exts[]={"",".DLL",".dll",".DlL",".sys"};
    static const char *vendors[]={"Microsoft Corporation","Twain Working Group","game studio","MiCroSoft","abc"};
    static const char *overrides[]={"dinput8=n,b","dinput8=disabled","REG=n,b","reg=b","d3d11,d3d10core=b","*global=native","steam.exe=n,b"};
    unsigned count=0;
    WCHAR text[1024];
    assert(!setenv("WINEDLLOVERRIDES","DXGI=b,n;D3D11,D3D10Core=b;d3d11=n,b;ignored=;vcruntime140.dll=n;D:\\bin\\reg=d;*plan=NATIVE;;plan=b, n ;Steam.exe=b;noequal;  , =n",1));
    for(unsigned round=0;round<ARRAY_SIZE(overrides)+2;round++) {
        if(round==1) {string(text,"D:\\games\\arc.exe");set_load_order_app_name(text);}
        if(round>=2) {string(text,overrides[round-2]);add_load_order_override(text);}
        for(unsigned variant=0;variant<9;variant++) {
            WCHAR version[1024]={0};
            struct pe_mapping_info map={0};
            if(variant>=4) {
                map.version_res=version;map.version_len=resource(version,vendors[variant-4]);
            }
            if(variant==2) map.image.wine_builtin=1;
            if(variant==3) map.image.wine_fakedll=1;
            for(unsigned dir=0;dir<ARRAY_SIZE(paths);dir++)
                for(unsigned name=0;name<ARRAY_SIZE(names);name++)
                    for(unsigned e=0;e<ARRAY_SIZE(exts);e++) {
                        char file[900];
                        snprintf(file,sizeof(file),"%s%s%s",paths[dir],names[name],exts[e]);
                        UNICODE_STRING nt={0};
                        nt.Buffer=text;nt.Length=2*string(text,file);nt.MaximumLength=nt.Length+2;
                        for(unsigned system=0;system<2;system++){
                            int lo=get_load_order(&nt,system,variant?&map:NULL);
                            assert(lo>=LO_DISABLED && lo<=LO_DEFAULT);
                            putchar('0'+lo);count++;
                        }
                    }
        }
    }
    fprintf(stderr,"%u load-order resolutions\n",count);
    return 0;
}
