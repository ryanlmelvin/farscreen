# Farscreen

A Windows client for macOS Screen Sharing, modelled on the Mac's built-in one.

Early skeleton: it can ask a server what logins it offers and open a viewer window on
a test pattern. It cannot connect to a screen yet.

```sh
cargo run -p farscreen -- probe my-mac.local   # what the Mac offers before login
cargo run -p farscreen                         # the viewer window
```

`AGENTS.md` has the commands and the layout.

## License

Copyright © 2026 Ryan L. Melvin. Licensed under the **GNU GPL version 3 only**; see
[LICENSE](LICENSE). Farscreen is not affiliated with Apple; macOS and Screen Sharing
are Apple's trademarks.
