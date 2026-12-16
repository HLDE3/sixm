# Built-in presentation settings (SlopRP fork)

This modified client adds two process environment settings, read once per DLL load:

- `SIXM_BUILTIN_MENU=0` disables the startup server browser, F8/pad menu,
  character-name prompt and built-in settings. Console commands that open these
  screens report that the menu is disabled. Use `connect <address>` in F9.
- `SIXM_NOTIFICATIONS=0` hides the loaded greeting and platform toast cards.
  Platform notices still go to the log and F9 console.

Unset variables or any value other than `0` retain the original behavior. Set
both variables to `1` before launching to restore the full platform interface.
Changing values requires a client restart or DLL reload.

The F9 console, game pause menu, resource NUI (including chat and its input), resource `ui.notify`, fades,
nameplates and voice indicator keep working. This is presentation configuration;
it does not change networking, permissions or server admission.
