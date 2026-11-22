"""Pack the demo into one HTML file with the Wasm module inlined as base64.

The dev page stays a set of separate files. This script only reads them and
writes demo/nodelinkviz.html, which a browser can open with no server.
"""

import base64
import pathlib
import sys
from urllib.parse import quote

DEMO = pathlib.Path(__file__).resolve().parent
GLUE_IMPORT = 'import init, { layoutJson } from "./pkg/nodelinkviz.js";\n'
INIT_CALL = "await init();"


def main() -> None:
    wasm_path = DEMO / "pkg" / "nodelinkviz.wasm"
    glue_path = DEMO / "pkg" / "nodelinkviz.js"
    missing = [path for path in (wasm_path, glue_path) if not path.is_file()]
    if missing:
        joined = ", ".join(str(path) for path in missing)
        sys.exit(f"missing {joined}; run ./demo/build.sh first")

    caller = (DEMO / "caller.js").read_text()
    if not caller.startswith(GLUE_IMPORT) or INIT_CALL not in caller:
        sys.exit("caller.js no longer loads the Wasm glue the way the packer expects")
    caller = caller[len(GLUE_IMPORT) :]
    caller = caller.replace(INIT_CALL, "await __wbg_init({ module_or_path: wasmBytes() });", 1)

    glue = glue_path.read_text()
    if "function __wbg_init(" not in glue or "function layoutJson(" not in glue:
        sys.exit("nodelinkviz.js from wasm-bindgen does not look like the expected loader")

    encoded = base64.b64encode(wasm_path.read_bytes()).decode("ascii")
    css = (DEMO / "demo.css").read_text()
    icon = "data:image/svg+xml," + quote((DEMO / "favicon.svg").read_text(), safe="")
    page = f"""<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>nodelinkviz</title>
  <link rel="icon" href="{icon}" type="image/svg+xml">
  <style>
{css}</style>
</head>
<body>
  <main>
    <header>
      <h1>nodelinkviz</h1>
      <p>Hover a card or an arrow. What it touches lights up.</p>
    </header>
    <div id="stage">Loading the layout…</div>
  </main>
  <script type="module">
const WASM_B64 = "{encoded}";
function wasmBytes() {{
  const raw = atob(WASM_B64);
  const bytes = new Uint8Array(raw.length);
  for (let i = 0; i < raw.length; i++) bytes[i] = raw.charCodeAt(i);
  return bytes;
}}

{glue}
{caller}
  </script>
</body>
</html>
"""
    if "</script>" in glue or "</script>" in caller:
        sys.exit("refusing to inline a script that contains a closing script tag")
    out = DEMO / "nodelinkviz.html"
    out.write_text(page)
    print(f"Wrote {out} ({out.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
