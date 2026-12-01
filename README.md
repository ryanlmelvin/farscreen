# Farscreen

A Windows client for macOS Screen Sharing, modelled on the Mac's built-in one.

Early skeleton: it can ask a server what logins it offers and open a viewer window on
a test pattern. It cannot connect to a screen yet.

```sh
cargo run -p farscreen -- probe my-mac.local   # what the Mac offers before login
cargo run -p farscreen                         # the viewer window
```

`AGENTS.md` has the commands and the layout.
