# Farscreen

A Windows client for macOS Screen Sharing, modelled on the Mac's built-in one.

It logs in with a Mac account's name and password, shows the screen in a window and
passes the mouse and keyboard through. It is early: it has a console instead of a
connect window, and the clipboard does not reach the Mac yet.

On the Mac, turn on Screen Sharing (System Settings, General, Sharing). On Windows:

```
farscreen my-mac.local              asks for the account name and password
farscreen ryan@10.0.0.5             the name given, the password asked for
farscreen check ryan@10.0.0.5       log in and report, without opening a window
farscreen probe my-mac.local        what the Mac offers before login
```

Run with no arguments (or double-click it) and it asks for the Mac too.

The Windows key is the Mac's Command key and Alt is its Option key. While the viewer
has the focus, the Windows key and whatever is pressed with it go to the Mac, not to
Windows; Alt+Tab still switches Windows' own windows. `--alt-is-command` trades the two
keys (and then Alt+Tab, Alt+Esc and Alt+Space go to the Mac as well), and
`--no-key-capture` gives the Windows key back to Windows.

The login encrypts the password in transit but does not prove the Mac is the one you
meant, and the screen itself is not encrypted: use it on a network you trust.

`AGENTS.md` has the commands and the layout.

## License

Copyright © 2026 Ryan L. Melvin. Licensed under the **GNU GPL version 3 only**; see
[LICENSE](LICENSE). Farscreen is not affiliated with Apple; macOS and Screen Sharing
are Apple's trademarks.
