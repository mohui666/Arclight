/*
 * Server-side atom management
 *
 * Copyright (C) 1999, 2000 Alexandre Julliard
 * Copyright (C) 2000 Turchanov Sergei
 *
 * This library is free software; you can redistribute it and/or
 * modify it under the terms of the GNU Lesser General Public
 * License as published by the Free Software Foundation; either
 * version 2.1 of the License, or (at your option) any later version.
 *
 * This library is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the GNU
 * Lesser General Public License for more details.
 *
 * You should have received a copy of the GNU Lesser General Public
 * License along with this library; if not, write to the Free Software
 * Foundation, Inc., 51 Franklin St, Fifth Floor, Boston, MA 02110-1301, USA
 */

#include "config.h"

#include <assert.h>
#include <stdlib.h>
#include <stdio.h>
#include <string.h>

#include "ntstatus.h"

#include "unicode.h"
#include "request.h"
#include "object.h"
#include "process.h"
#include "handle.h"
#include "user.h"
#include "winuser.h"

/* Arclight: keep Wine object lifetime, NLS and request dispatch at the ABI. */
struct atom_table { struct object obj; void *state; };
C_ASSERT(sizeof(atom_t) == 4);
C_ASSERT(MAX_ATOM_LEN == 255);
extern void arc_fold(const WCHAR *, WCHAR *, size_t);
extern void *arc_atom_create(void);
extern void arc_atom_free(void *);
extern atom_t arc_atom_lookup(void *,const WCHAR *,const WCHAR *,size_t,int);
extern atom_t arc_atom_grab(void *,atom_t);
extern void arc_atom_drop(void *,atom_t);
extern const WCHAR *arc_atom_info(void *,atom_t,int *,unsigned int *);
extern size_t arc_atom_size(const void *);
static void atom_table_dump( struct object *obj, int verbose );
static void atom_table_destroy( struct object *obj );

static const struct object_ops atom_table_ops =
{
    .size    = sizeof(struct atom_table),
    .type    = &no_type,
    .dump    = atom_table_dump,
    .destroy = atom_table_destroy,
};

static struct atom_table *global_table;
static struct atom_table *user_table;

static void add_atom_asciiz( struct atom_table *table, const char *name )
{
    WCHAR buffer[MAX_ATOM_LEN + 1];
    struct unicode_str str = { buffer, strlen( name ) * sizeof(WCHAR) };
    for (int i = 0; i < str.len / sizeof(WCHAR); i++) buffer[i] = name[i];
    add_atom( table, str );
}

struct object *create_atom_table(void)
{
    struct atom_table *table;

    if (!(table = alloc_object( &atom_table_ops ))) return NULL;
    if (!(table->state = arc_atom_create())) { release_object(table); return NULL; }
    return &table->obj;
}

void set_global_atom_table( struct object *obj )
{
    assert( obj->ops == &atom_table_ops );
    global_table = (struct atom_table *)obj;
    make_object_permanent( obj );
    grab_object( obj );

    add_atom_asciiz( global_table, "StdExit" );
    add_atom_asciiz( global_table, "StdNewDocument" );
    add_atom_asciiz( global_table, "StdOpenDocument" );
    add_atom_asciiz( global_table, "StdEditDocument" );
    add_atom_asciiz( global_table, "StdNewfromTemplate" );
    add_atom_asciiz( global_table, "StdCloseDocument" );
    add_atom_asciiz( global_table, "StdShowItem" );
    add_atom_asciiz( global_table, "StdDoVerbItem" );
    add_atom_asciiz( global_table, "System" );
    add_atom_asciiz( global_table, "OLEsystem" );
    add_atom_asciiz( global_table, "StdDocumentName" );
    add_atom_asciiz( global_table, "Protocols" );
    add_atom_asciiz( global_table, "Topics" );
    add_atom_asciiz( global_table, "Formats" );
    add_atom_asciiz( global_table, "Status" );
    add_atom_asciiz( global_table, "EditEnvItems" );
    add_atom_asciiz( global_table, "True" );
    add_atom_asciiz( global_table, "False" );
    add_atom_asciiz( global_table, "Change" );
    add_atom_asciiz( global_table, "Save" );
    add_atom_asciiz( global_table, "Close" );
    add_atom_asciiz( global_table, "MSDraw" );
    add_atom_asciiz( global_table, "CC32SubclassInfo" );
}

struct atom_table *get_global_atom_table(void)
{
    return global_table;
}

void set_user_atom_table( struct object *obj )
{
    assert( obj->ops == &atom_table_ops );
    user_table = (struct atom_table *)obj;
    make_object_permanent( obj );
    grab_object( obj );

    add_atom_asciiz( user_table, "USER32" );
    add_atom_asciiz( user_table, "ObjectLink" );
    add_atom_asciiz( user_table, "OwnerLink" );
    add_atom_asciiz( user_table, "Native" );
    add_atom_asciiz( user_table, "Binary" );
    add_atom_asciiz( user_table, "FileName" );
    add_atom_asciiz( user_table, "FileNameW" );
    add_atom_asciiz( user_table, "NetworkName" );
    add_atom_asciiz( user_table, "DataObject" );
    add_atom_asciiz( user_table, "Embedded Object" );
    add_atom_asciiz( user_table, "Embed Source" );
    add_atom_asciiz( user_table, "Custom Link Source" );
    add_atom_asciiz( user_table, "Link Source" );
    add_atom_asciiz( user_table, "Object Descriptor" );
    add_atom_asciiz( user_table, "Link Source Descriptor" );
    add_atom_asciiz( user_table, "OleDraw" );
    add_atom_asciiz( user_table, "PBrush" );
    add_atom_asciiz( user_table, "MSDraw" );
    add_atom_asciiz( user_table, "Ole Private Data" );
    add_atom_asciiz( user_table, "Screen Picture" );
    add_atom_asciiz( user_table, "OleClipboardPersistOnFlush" );
    add_atom_asciiz( user_table, "MoreOlePrivateData" );
    add_atom_asciiz( user_table, "Button" );
    add_atom_asciiz( user_table, "Edit" );
    add_atom_asciiz( user_table, "Static" );
    add_atom_asciiz( user_table, "ListBox" );
    add_atom_asciiz( user_table, "ScrollBar" );
    add_atom_asciiz( user_table, "ComboBox" );
}

struct atom_table *get_user_atom_table(void)
{
    return user_table;
}

static void atom_table_dump(struct object *obj, int verbose)
{
    void *state = ((struct atom_table *)obj)->state;
    size_t n;
    if (!state) return;
    n = arc_atom_size(state);
    fprintf(stderr, "Atom table size=%zu\n", n);
    if (!verbose) return;
    for (size_t i = 1; i < n; ++i)
    {
        int refs;
        unsigned int len;
        const WCHAR *name = arc_atom_info(state, 0xc000+i, &refs, &len);
        if (!name) continue;
        fprintf(stderr, "  %04x: ref=%d \"", (unsigned int)(0xc000+i), refs);
        dump_strW(name, len, stderr, "\"\"");
        fprintf(stderr, "\"\n");
    }
}
static void atom_table_destroy(struct object *obj) { arc_atom_free(((struct atom_table *)obj)->state); }

static atom_t lookup(struct atom_table *table, struct unicode_str s, int add)
{
    WCHAR key[MAX_ATOM_LEN];
    if (!table || s.len % 2 || s.len > sizeof(key)) { set_error(STATUS_INVALID_PARAMETER); return 0; }
    arc_fold(s.str, key, s.len / 2);
    return arc_atom_lookup(table->state, s.str, key, s.len / 2, add);
}
atom_t add_atom(struct atom_table *t, struct unicode_str s) { return lookup(t, s, 1); }
atom_t find_atom(struct atom_table *t, struct unicode_str s) { return lookup(t, s, 0); }
atom_t grab_atom(struct atom_table *t, atom_t id)
{
    if (id < 0xc000) return id;
    if (!t) { set_error(STATUS_INVALID_HANDLE); return 0; }
    return arc_atom_grab(t->state, id);
}
void release_atom(struct atom_table *t, atom_t id)
{
    if (id >= 0xc000 && t) arc_atom_drop(t->state, id);
}
DECL_HANDLER(add_atom) { reply->atom = add_atom(global_table, get_req_unicode_str()); }
DECL_HANDLER(delete_atom) { arc_atom_drop(global_table->state, req->atom); }
DECL_HANDLER(find_atom) { reply->atom = find_atom(global_table, get_req_unicode_str()); }
DECL_HANDLER(add_user_atom) { reply->atom = add_atom(user_table, get_req_unicode_str()); }
static void send_name(struct atom_table *t, atom_t id, int *count, unsigned int *total)
{
    const WCHAR *name = arc_atom_info(t->state, id, count, total);
    if (name) set_reply_data(name, min(*total, get_reply_max_size()));
    else set_error(STATUS_INVALID_HANDLE);
}
DECL_HANDLER(get_atom_information)
{
    reply->pinned = 0;
    send_name(global_table, req->atom, &reply->count, &reply->total);
}
DECL_HANDLER(get_user_atom_name)
{
    int refs;
    send_name(user_table, req->atom, &refs, &reply->total);
}
