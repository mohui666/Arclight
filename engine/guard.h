/* SPDX-License-Identifier: LGPL-2.1-or-later
 * Called only by the Wine server's poll thread. See server/src/guard.rs. */
#ifndef ARCLIGHT_GUARD_H
#define ARCLIGHT_GUARD_H
#include <errno.h>
#include <fcntl.h>
#include <unistd.h>
extern int arc_open(const char *path, int flags, mode_t mode, unsigned int process);
#endif
