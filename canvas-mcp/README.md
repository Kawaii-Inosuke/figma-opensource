# Design Canvas MCP

Lets Claude (Desktop or Code) design inside the open design app (the Frameforge build in `../figma-opensource`).

- Works in the file you name in the prompt ("in the pricing deck"), or else in the file you have in front. If no file is open, it creates one. A named file is edited in place without switching your tab, so you can keep working in another file. If a name matches several files or none, Claude asks instead of guessing.
- Every new design is a new top-level frame placed in free canvas space to the right of what is already there. "Make another one" never touches the existing design.
- Every Claude change is one undo step, so Ctrl+Z reverts a whole turn.
- Design systems in `design-systems/<id>/` install into a file as variables (colours, radii, spacing), text styles and fonts. FCC (Flipkart Commerce Cloud) is included.

## How it connects

```
Claude ──stdio MCP──> src/server.js ──TCP 127.0.0.1:7979 (token)──> app window
```

If the app is not running, the connector starts it with `--control 7979` and a token it keeps in `~/.design-canvas/control.json`. If you start the app yourself, use the same port and token:

```powershell
$env:FRAMEFORGE_CONTROL_TOKEN = (Get-Content ~/.design-canvas/control.json | ConvertFrom-Json).token
& "..\figma-opensource\target\release\frameforge.exe" --control 7979
```

Overrides: `DESIGN_CANVAS_APP` (path to the app exe), `DESIGN_CANVAS_PORT`, `DESIGN_CANVAS_TOKEN`.

## Claude Desktop

In `%APPDATA%\Claude\claude_desktop_config.json`, under `mcpServers`:

```json
"design-canvas": { "command": "C:\\Program Files\\nodejs\\node.exe", "args": ["d:\\91Ninjas work projects\\design system\\canvas-mcp\\src\\server.js"] }
```

Claude Code: `claude mcp add design-canvas -- node "d:/91Ninjas work projects/design system/canvas-mcp/src/server.js"`

## Tools

| Tool | What it does |
|---|---|
| `list_files` / `open_file` | The open files (which one is in front) / open one from disk |
| `current_file` | The target file (named via `file`, else the one in front, created if none), the designs on its page, and the next free spot |
| `list_design_systems` / `get_design_system` | Available systems; tokens, design language and rules |
| `apply_design_system` | Installs a system into the file as variables, text styles and fonts |
| `create_design` | A new design (frame plus layer tree) in free space, or `beside` another design; one undo step; returns a preview |
| `edit_design` | Engine commands on existing layers as one undo step |
| `inspect` / `preview` | Layer tree or one layer's properties / PNG render |
| `run_command` / `list_commands` | Any app command |
| `new_file`, `save_file`, `undo`, `status` | |

Every tool that touches a file takes an optional `file`: a name as the user says it, a partial name ("beta" finds "Beta Deck"), an id from `list_files`, or a path.

## Adding a design system

Make a folder `design-systems/<id>/` containing:

- `DESIGN.md`: YAML front matter with `colors`, `typography`, `rounded`, `spacing` and `components`, and the design language as the body.
- `critic_rules.md` (optional)
- `assets/fonts/*.woff2|ttf` (optional)
- `past/` (optional)

## Test

```powershell
npm install
npm run smoke                 # MCP handshake + design systems (no app needed)
node test/smoke.js --app      # drives the app: FCC install, two designs side by side, an edit
node test/multifile.js        # several open files: named file vs file in front, no tab switching
```

## One permission
By default the server shows ONE tool, `design`. Each capability (plan_design, create_design, preview, ...) is an
`action` of it, with its parameters in `args`, so an app like Claude Desktop asks for permission once ("Always
allow"). Each action's args are still checked, and a wrong call gets the right args back in the error. To get the
older layout with one tool per action, set `DESIGN_CANVAS_TOOLS=all` in the server's env.

