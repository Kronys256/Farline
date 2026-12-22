## Shipped beside the application

On Windows only (on Linux, WireGuard is part of the kernel):

| File | What it is | Licence |
|---|---|---|
| `tunnel.dll` | The WireGuard tunnel service, built unmodified from [wireguard-windows](https://git.zx2c4.com/wireguard-windows/) v1.1.1 (`embeddable-dll-service`). It contains wireguard-windows, wireguard-go and the Go standard library. | MIT (wireguard-windows, wireguard-go), BSD-3-Clause (Go) |
| `wireguard.dll` | [WireGuardNT](https://git.zx2c4.com/wireguard-nt/) 1.1, the prebuilt binary from download.wireguard.com, unmodified. Used only through its `wireguard.h` API. | WireGuard LLC Prebuilt Binaries License, reproduced in `wireguard-nt-LICENSE.txt` beside it |

### wireguard-windows

```text
Copyright (C) 2018-2026 WireGuard LLC. All Rights Reserved.

Permission is hereby granted, free of charge, to any person obtaining a
copy of this software and associated documentation files (the "Software"),
to deal in the Software without restriction, including without limitation
the rights to use, copy, modify, merge, publish, distribute, sublicense,
and/or sell copies of the Software, and to permit persons to whom the
Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
DEALINGS IN THE SOFTWARE.
```

wireguard-go is under the same MIT licence, copyright WireGuard LLC. The Go standard library is under the BSD-3-Clause licence, Copyright 2009 The Go Authors (https://go.dev/LICENSE).

## Data and fonts in the interface

- Country outlines: [Natural Earth](https://www.naturalearthdata.com/) (public domain), through [world-atlas](https://github.com/topojson/world-atlas) (ISC).
- Flags: [flag-icons](https://github.com/lipis/flag-icons) (MIT).
- Fonts: Young Serif (The Young Serif Project Authors) and JetBrains Mono (JetBrains), under the SIL Open Font License 1.1, through Fontsource. The interface text uses a font of the system (Segoe UI on Windows), not redistributed.
- Icons: [Lucide](https://lucide.dev/) (ISC).
