# The icon of the application

`app-icon.png` is the icon of WebCyclone on macOS: a canvas of 1024 by 1024 with a tile of 824 with round
corners in its middle, transparent around it, as the icon grid of macOS asks. The picture is flat, of two
colours: on a tile of the colour aqua splash (`#85CED1`) the prompt of a terminal, `>_`, stands between the
curly braces of code — an IDE, not only a terminal.

`app-icon.svg` is its source, drawn for the project by hand as a vector picture (2026-12-17); the owner of the
project chose it from six such pictures. `app-icon.png` is that file drawn at 1024 by 1024 on a transparent
ground (any renderer of SVG does it; it was a browser without a window). No font is used: the signs are
strokes. It is a part of the product under its license, Apache 2.0. No mark of a company or of another
product is used.

The icon before it, a cyclone seen from above (2026-12-01), is in the history of the repository.

`scripts/install-macos.sh` makes `WebCyclone.icns` of the PNG for the bundle (`sips`, `iconutil`).
