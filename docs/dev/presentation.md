# Built-in presentation settings (SlopRP fork)

The console binding also accepts `Backtick` (Windows VK_OEM_3, 0xC0).
The SlopRP client profile assigns it to the console and moves roster to F9.
Other console keys and the fixed Ctrl+Shift+F8 recovery gesture still work.

Remembered SlopRP credentials use `SLOPRP_USER_DATA_DIR/auth/<certificate>/session.dpapi`.
The SlopRP launcher sets the root to the real user's `%LOCALAPPDATA%/SlopRP`
before isolating the runtime's LOCALAPPDATA. Without the override the native
module uses `%LOCALAPPDATA%/SlopRP`. Current-user DPAPI and certificate scoping
are retained. The first resource load migrates a valid legacy project token by
decrypting with its old path and re-encrypting with its new path, then removes
the old file. A valid destination is kept. Failed migration does not stop the
password sign-in screen; credentials are never logged.

This modified client adds three process environment settings, read once per DLL load:

- `SIXM_BUILTIN_MENU=0` disables the startup server browser, F8/pad menu,
  character-name prompt and built-in settings. Console commands that open these
  screens report that the menu is disabled. Use `connect <address>` in F9.
- `SIXM_NOTIFICATIONS=0` hides the loaded greeting and platform toast cards.
  Platform notices still go to the log and F9 console.
- `SIXM_STOCK_MENUS=0` skips the client scripts and pages of optional stock
  tools: `peds`, `roster`, `race`, `weapons`, `moderation`, `car-tools`,
  `god` and `waypoint`. Their client actions are disabled together with the UI;
  files and server scripts remain intact. The voice resource still runs, but
  its optional NUI page is not mounted; native proximity voice remains available.
  `chat`, `slop-core`, persistence, traffic and custom resources still start.

Unset variables or any value other than `0` retain the original behavior. Set
all three variables to `1` before launching to restore the full platform interface.
Changing values requires a client restart or DLL reload.

The F9 console, game pause menu, resource NUI (including chat and its input), resource `ui.notify`, fades,
nameplates and voice indicator keep working. This is presentation configuration;
it does not change networking, permissions or server admission.
