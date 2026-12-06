# Custom icons

Icons Lucide lacks. Each `<name>.svg` here becomes the Stube icon `<name>`; it must not also appear in `../icons.json`.

Draw on a `0 0 24 24` viewBox with strokes only. `make tokens` rewrites the root to `stroke="currentColor"`, `fill="none"` and `stroke-width="1.75"` with round caps and joins. `make tokens-check` refuses elements other than basic shapes and `<g>`, event and link attributes, and literal colours.
