/*
 * Waitable timers management
 *
 * Copyright (C) 1999 Alexandre Julliard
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
#include <stdio.h>
#include <stdlib.h>
#include <sys/time.h>
#include <sys/types.h>
#include <stdarg.h>

#include "ntstatus.h"
#include "windef.h"
#include "winternl.h"

#include "file.h"
#include "handle.h"
#include "request.h"

static const WCHAR timer_name[] = {'T','i','m','e','r'};

struct type_descr timer_type =
{
    { timer_name, sizeof(timer_name) },   /* name */
    TIMER_ALL_ACCESS,                     /* valid_access */
    {                                     /* mapping */
        STANDARD_RIGHTS_READ | TIMER_QUERY_STATE,
        STANDARD_RIGHTS_WRITE | TIMER_MODIFY_STATE,
        STANDARD_RIGHTS_EXECUTE | SYNCHRONIZE,
        TIMER_ALL_ACCESS
    },
};

/* ABI only. The scheduler, APC lifetime and ownership of pending
   callbacks are implemented in crates/server/src/timer.rs. */
struct timer
{
    struct object obj;
    struct object *sync;
    uint64_t state[6];
};
struct timer_init_data { int manual; };

extern timeout_t arc_timer_due( const void *state );
extern int arc_timer_stop( void *state, void *obj, int destroy );
extern int arc_timer_set( void *state, void *obj, timeout_t due, unsigned int period,
                          client_ptr_t callback, client_ptr_t arg, timeout_t wall, timeout_t mono );
extern void arc_timer_fire( void *state, void *obj, timeout_t wall, timeout_t mono );
extern int arc_timer_slot( const void *slot );
extern const void *arc_msync_slot( unsigned int idx );

static void expire_timer( void *arg )
{
    struct timer *timer = arg;
    arc_timer_fire( timer->state, timer, current_time, monotonic_time );
}

void *arc_timer_schedule( struct timer *timer, timeout_t delay )
{
    return add_timeout_user( delay, expire_timer, timer );
}

void *arc_timer_thread(void) { return grab_object( current ); }

void arc_timer_drop( struct timer *timer, struct thread *thread, int cancel )
{
    if (cancel) thread_cancel_apc( thread, &timer->obj, APC_USER );
    release_object( thread );
}

int arc_timer_queue( struct timer *timer, struct thread *thread,
                     client_ptr_t func, client_ptr_t arg, timeout_t utc )
{
    union apc_call data = {0};
    data.type = APC_USER;
    data.user.func = func;
    data.user.args[0] = arg;
    data.user.args[1] = (unsigned int)utc;
    data.user.args[2] = (unsigned int)(utc >> 32);
    return thread_queue_apc( NULL, thread, &timer->obj, &data );
}

int arc_timer_state( struct timer *timer )
{
#ifndef ARC_WINE_ARM
    if (get_inproc_device_fd() >= 0)
    {
        int idx = get_inproc_sync_fd( (struct inproc_sync *)timer->sync );
        return idx > 0 && arc_timer_slot( arc_msync_slot( idx ) );
    }
#endif
    /* On macOS protocol 995 the event callback itself reads MSync v6.
       Never interpret that shared memory as a WineCX slot. */
    return timer->sync->ops->signaled( timer->sync, NULL );
}

void arc_timer_signal( struct timer *timer, int set )
{
    if (set) signal_sync( timer->sync );
    else reset_sync( timer->sync );
}

static void timer_dump( struct object *obj, int verbose )
{
    struct timer *timer = (struct timer *)obj;
    fprintf( stderr, "Timer when=%s\n", get_timeout_str( abstime_to_timeout( arc_timer_due( timer->state ) ) ) );
}

static bool timer_init( struct object *obj, const void *init_data )
{
    const struct timer_init_data *data = init_data;
    struct timer *timer = (struct timer *)obj;
    memset( timer->state, 0, sizeof(timer->state) );
    return !!(timer->sync = create_internal_sync( data->manual, 0 ));
}

static struct object *timer_get_sync( struct object *obj )
{
    return grab_object( ((struct timer *)obj)->sync );
}

static void timer_destroy( struct object *obj )
{
    struct timer *timer = (struct timer *)obj;
    arc_timer_stop( timer->state, timer, 1 );
    if (timer->sync) release_object( timer->sync );
}

static const struct object_ops timer_ops =
{
    .size = sizeof(struct timer), .type = &timer_type,
    .dump = timer_dump, .init = timer_init,
    .get_sync = timer_get_sync, .destroy = timer_destroy,
};

/* create a timer */
DECL_HANDLER(create_timer)
{
    struct timer_init_data data = { .manual = req->manual };
    struct object_params params = { .ops = &timer_ops, .access = req->access, .init_data = &data };

    if (!get_req_object_attributes( &params )) return;
    reply->handle = create_named_obj_handle( current->process, &params );
    if (params.root) release_object( params.root );
}

/* open a handle to a timer */
DECL_HANDLER(open_timer)
{
    reply->handle = open_object( current->process, req->rootdir, req->access,
                                 &timer_ops, get_req_unicode_str(), req->attributes );
}

/* set a waitable timer */
DECL_HANDLER(set_timer)
{
    struct timer *timer;

    if ((timer = (struct timer *)get_handle_obj( current->process, req->handle,
                                                 TIMER_MODIFY_STATE, &timer_ops )))
    {
        reply->signaled = arc_timer_set( timer->state, timer, req->expire, req->period, req->callback, req->arg, current_time, monotonic_time );
        release_object( timer );
    }
}

/* cancel a waitable timer */
DECL_HANDLER(cancel_timer)
{
    struct timer *timer;

    if ((timer = (struct timer *)get_handle_obj( current->process, req->handle,
                                                 TIMER_MODIFY_STATE, &timer_ops )))
    {
        reply->signaled = arc_timer_stop( timer->state, timer, 0 );
        release_object( timer );
    }
}

/* Get information on a waitable timer */
DECL_HANDLER(get_timer_info)
{
    struct timer *timer;

    if ((timer = (struct timer *)get_handle_obj( current->process, req->handle,
                                                 TIMER_QUERY_STATE, &timer_ops )))
    {
        reply->when      = arc_timer_due( timer->state );
        reply->signaled  = arc_timer_state( timer );
        release_object( timer );
    }
}
