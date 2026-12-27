/* Shared with crates/xinput/src/lib.rs. Keep the Wine DLL entrypoints,
 * controller thread, device enumeration and HID I/O in the Wine adapter. */
#ifndef ARCLIGHT_INPUT_H
#define ARCLIGHT_INPUT_H
_Static_assert(sizeof(XINPUT_STATE) == 16 && sizeof(XINPUT_GAMEPAD) == 12, "XInput state ABI");
_Static_assert(sizeof(XINPUT_VIBRATION) == 4 && sizeof(XINPUT_KEYSTROKE) == 8, "XInput output ABI");
extern LONG __cdecl arc_pad_axis(ULONG, ULONG, LONG, LONG, LONG, LONG);
extern WORD __cdecl arc_pad_buttons(const USHORT *, ULONG, ULONG, ULONG);
extern void __cdecl arc_pad_publish(XINPUT_STATE *, const XINPUT_STATE *);
extern DWORD __cdecl arc_pad_key(DWORD, const XINPUT_GAMEPAD *, XINPUT_GAMEPAD *, XINPUT_KEYSTROKE *);
extern int __cdecl arc_pad_rumble(XINPUT_VIBRATION *, const XINPUT_VIBRATION *, int);
#endif
