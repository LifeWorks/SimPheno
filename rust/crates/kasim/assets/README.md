# Embedded assets

`kasim` embeds these files in the dynamic influence map HTML page
(`outputs.rs`, `print_html_din`; OCaml's `Pp_html` includes the same files
as strings). They are copies, byte for byte, of the repository's
`gui/js_lib/` files (Phase 12, from commit 57ae38dac), so that building
`rust/` reads nothing outside it:

| file | source | sha256 |
|---|---|---|
| `js_lib/viz/common.js` | `gui/js_lib/viz/common.js` | `3e70a03b180633ccaf80a53fb08ba3c00fe39cd954a654ca9adce7e5500c3634` |
| `js_lib/flux.js` | `gui/js_lib/flux.js` | `de860e6d6737e45e693c85058b7786b349a379861675a74f2abaf8f3432e837a` |

If the GUI files change while both trees exist, copy them again.
