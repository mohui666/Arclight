/* SPDX-License-Identifier: LGPL-2.1-or-later
 * Unix registry and process adapter for the Rust load-order resolver.
 * Adapted from Wine dlls/ntdll/unix/loadorder.c
 * Copyright 1999 Bertho Stultiens
 * Copyright 2003 Alexandre Julliard
 */
#include "config.h"
#include <limits.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdlib.h>
#include <string.h>
#include "ntstatus.h"
#include "windef.h"
#include "winternl.h"
#include "unix_private.h"
#include "wine/debug.h"
WINE_DEFAULT_DEBUG_CHANNEL(module);

struct arc_rules;
typedef size_t (*read_value)(HANDLE, const WCHAR *, size_t, WCHAR *, size_t);
struct arc_query {
    const struct arc_rules *rules;
    HANDLE standard, application;
    read_value read;
    const WCHAR *path;
    size_t length;
    const void *version;
    size_t bytes;
    unsigned int system, main_loaded, native;
};
C_ASSERT(LO_INVALID == 0 && LO_DISABLED == 1 && LO_NATIVE == 2 && LO_BUILTIN == 3);
C_ASSERT(LO_NATIVE_BUILTIN == 4 && LO_BUILTIN_NATIVE == 5 && LO_DEFAULT == 6);
C_ASSERT(sizeof(struct arc_query) == 80 && offsetof(struct arc_query,system) == 64);
extern struct arc_rules *arc_order_new(int (*compare)(const WCHAR *,const WCHAR *,size_t));
extern void arc_order_feed(struct arc_rules *, const WCHAR *, size_t);
extern enum loadorder arc_order_resolve(const struct arc_query *);

static pthread_once_t once = PTHREAD_ONCE_INIT;
static pthread_rwlock_t lock = PTHREAD_RWLOCK_INITIALIZER;
static HANDLE standard, application;
static int main_loaded;
static struct arc_rules *rules; /* one table for the process lifetime */

static int compare_names(const WCHAR *a, const WCHAR *b, size_t n)
{
    return wcsnicmp(a, b, (int)n);
}

static void initialize(void)
{
    const char *env = getenv("WINEDLLOVERRIDES");
    WCHAR *text;
    size_t n;

    open_hkcu_key("Software\\Wine\\DllOverrides", &standard);
    rules = arc_order_new(compare_names);
    if (!env || !(n = strlen(env)) || n > INT_MAX) return;
    if (!(text = malloc(n * sizeof(*text)))) return;
    n = ntdll_umbstowcs(env, n, text, n);
    arc_order_feed(rules, text, n);
    free(text);
}

/* Keep the WineCX late override entry point for client integrations. */
__attribute__((visibility("default")))
void add_load_order_override(const WCHAR *entry)
{
    if (!entry) return;
    pthread_once(&once, initialize);
    pthread_rwlock_wrlock(&lock);
    arc_order_feed(rules, entry, wcslen(entry));
    pthread_rwlock_unlock(&lock);
}

void set_load_order_app_name(const WCHAR *app_name)
{
    static const WCHAR suffix[] = {'\\','D','l','l','O','v','e','r','r','i','d','e','s',0};
    const WCHAR *base = wcsrchr(app_name, '\\');
    HANDLE root, key = 0, old;
    OBJECT_ATTRIBUTES attr;
    UNICODE_STRING name;
    size_t units;

    if (base) app_name = base + 1;
    units = wcslen(app_name) + ARRAY_SIZE(suffix);
    if (units <= USHRT_MAX / sizeof(WCHAR) &&
        !open_hkcu_key("Software\\Wine\\AppDefaults", &root))
    {
        if ((name.Buffer = malloc(units * sizeof(WCHAR))))
        {
            name.Length = (units - 1) * sizeof(WCHAR);
            name.MaximumLength = units * sizeof(WCHAR);
            wcscpy(name.Buffer, app_name);
            wcscat(name.Buffer, suffix);
            InitializeObjectAttributes(&attr, &name, 0, root, NULL);
            NtOpenKey(&key, KEY_ALL_ACCESS, &attr);
            free(name.Buffer);
        }
        NtClose(root);
    }
    pthread_rwlock_wrlock(&lock);
    old = application;
    application = key;
    main_loaded = 1;
    pthread_rwlock_unlock(&lock);
    if (old) NtClose(old);
}

static size_t query_value(HANDLE key, const WCHAR *module, size_t len, WCHAR *result, size_t capacity)
{
    union { KEY_VALUE_PARTIAL_INFORMATION info; unsigned char bytes[80]; } value;
    UNICODE_STRING name;
    DWORD bytes;
    if (len > USHRT_MAX / sizeof(WCHAR)) return SIZE_MAX;
    name.Buffer = (WCHAR *)module;
    name.MaximumLength = name.Length = len * sizeof(WCHAR);
    if (NtQueryValueKey(key, &name, KeyValuePartialInformation, &value, sizeof(value), &bytes))
        return SIZE_MAX;
    if (bytes < offsetof(KEY_VALUE_PARTIAL_INFORMATION, Data) || bytes > sizeof(value) ||
        value.info.DataLength > bytes - offsetof(KEY_VALUE_PARTIAL_INFORMATION, Data) ||
        value.info.DataLength % sizeof(WCHAR) || value.info.DataLength > capacity * sizeof(WCHAR))
        return SIZE_MAX;
    memcpy(result,value.info.Data,value.info.DataLength);
    return value.info.DataLength / sizeof(WCHAR);
}

enum loadorder get_load_order(const UNICODE_STRING *name, BOOL system, const struct pe_mapping_info *map)
{
    struct arc_query query = {0};
    enum loadorder order;
    pthread_once(&once, initialize);
    query.path = name->Buffer;
    query.length = name->Length / sizeof(WCHAR);
    query.system = system;
    query.read = query_value;
    if (map && !map->image.wine_builtin && !map->image.wine_fakedll)
    {
        query.native = 1;
        query.version = map->version_res;
        query.bytes = map->version_len;
    }
    pthread_rwlock_rdlock(&lock);
    query.rules = rules;
    query.standard = standard;
    query.application = application;
    query.main_loaded = main_loaded;
    order = arc_order_resolve(&query);
    pthread_rwlock_unlock(&lock);
    TRACE("Rust load order %u for %s\n",order,debugstr_us(name));
    return order;
}
