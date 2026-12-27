/* WineCX server handle table bridge. See engine/NOTICE. */
#ifndef ARCLIGHT_KERNEL_H
#define ARCLIGHT_KERNEL_H
struct arc_nt_table;
struct arc_nt_stats { unsigned int capacity, live; int last; };
struct handle_entry { struct object *ptr; unsigned int access; };
_Static_assert(sizeof(struct handle_entry) == 16, "WineCX x86_64 handle ABI");
_Static_assert(sizeof(obj_handle_t) == 4, "WineCX handle size");
extern struct arc_nt_table *arc_nt_create(unsigned int);
extern void arc_nt_destroy(struct arc_nt_table *);
extern struct arc_nt_stats arc_nt_stats(const struct arc_nt_table *);
extern obj_handle_t arc_nt_alloc(struct arc_nt_table *, struct object *, unsigned int);
extern struct handle_entry arc_nt_lookup(const struct arc_nt_table *, obj_handle_t);
extern int arc_nt_take(struct arc_nt_table *, obj_handle_t, struct object *);
extern int arc_nt_flags(struct arc_nt_table *, obj_handle_t, unsigned int, unsigned int);
extern int arc_nt_reassign(struct arc_nt_table *, obj_handle_t, struct object *, unsigned int);
extern unsigned int arc_nt_count(const struct arc_nt_table *, const struct object *);
extern struct handle_entry arc_nt_next(const struct arc_nt_table *, obj_handle_t *);
extern void arc_nt_inherit(struct arc_nt_table *, const struct arc_nt_table *,
                           const obj_handle_t *, unsigned int, const obj_handle_t *);
#endif
