# Kubuno Maps for Linux

`kubuno-maps-desktop-linux` (binary `kubuno-maps-desktop`): the app of
[`../common`](../common/kubuno-maps-desktop-common) with the local clock and the real map window,
[`kubuno-maps-desktop-ui`](../common/kubuno-maps-desktop-ui) - the same window, map surface (OpenFreeMap tiles) and
resources as the Windows app - run by the Kubuno desktop framework's portable host (the X11 or Wayland backend, the CPU renderer).
`--text` keeps the text interface (the opening view), which is also what the app shows when no display server is
reachable.

```sh
cargo run -p kubuno-maps-desktop-linux -- --sample             # from desktop/: the map window
cargo run -p kubuno-maps-desktop-linux -- --sample --dark --culture en
cargo run -p kubuno-maps-desktop-linux -- --sample --text      # the text UI
```

Tiles are downloaded on demand and cached on disk, so the first view needs network access. Not available here yet (they
arrive with the platform services of the framework): the system file dialogs and notifications.
