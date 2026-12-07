# Plugins for Delta X Software Pro

A plugin adds a tool to the app: a page with its own controls that reads the project and
writes taught points and programs, which the user then reads and runs. It never moves a
device. **Delta X Art** (`art/`) is the first one.

## The file

A plugin is one `.dxplugin` file, JSON:

```json
{
  "format": "dxplugin/1",
  "manifest": { … },
  "icon": "<svg …>…</svg>",
  "page": "<!doctype html>…"
}
```

`icon` is optional: an SVG text or a `data:image/png;base64,…` URL, at most 256 KB. `page`
is one HTML document with everything inside it: the page cannot load anything from
anywhere. The whole file is at most 20 MB.

The manifest:

| Field | |
|---|---|
| `id` | Lowercase words with dots, like `com.example.engrave`; at most 64 characters. Installing a file with the same id replaces the plugin. |
| `version` | `1.2.3`. |
| `sdk` | `1`. An app older than the SDK a plugin needs refuses it. |
| `name`, `description` | By language: `{ "en": "…", "vi": "…" }`. `en` is required. |
| `author` | Who made it. |
| `homepage`, `license` | Optional. A homepage is an `https://` address. |
| `namespace` | A capital letter, then 1 to 15 letters or digits, like `Art`. The plugin's taught points begin with it. |
| `permissions` | What it may do, from the list below. The app shows it before installing. |

## What a page may ask

The page runs in a sealed frame: no network, no access to the app's window, files or
devices. It talks to the app with messages; `sdk/index.ts` wraps them.

| Call (SDK) | Needs | |
|---|---|---|
| `project()` | `project.read` | The project's name; its robots with model, reach (`workspace`), whether connected, simulated and homed, and where the tool is; the taught points. |
| `savePoint({ name, x, y, z })` | `points.write` | A taught point; its name must begin with the namespace. |
| `saveProgram({ name, source, device? })` | `programs.write` | Creates the program, or replaces the one this plugin made with that name. The app puts a first line that marks it as the plugin's: a program without it, or one that is running, is never replaced. |
| `openProgram(id)` | – | Shows a program in the editor. |
| `load()`, `save(value)` | – | The plugin's own settings for the open project, at most 1 MB of JSON. |
| `readDrawing(fileName, text, width)` | – | An SVG or DXF text as strokes in mm, centred on 0. |
| `drawingProgram(request)` | – | The app's drawing program for groups of strokes (one per pen): heights, speeds, a pen change between groups, a tilted surface, and how long it takes. It writes; it saves nothing. |
| `stop()` | – | STOP everything, as the app's button. The SDK sends it for Esc. |
| `context()`, `onContext(fn)` | – | The app's language, light or dark, and its colours (also set as CSS variables `--dx-bg`, `--dx-text`, `--dx-accent`…). |
| `onProjectChange(fn)` | – | The project changed: a robot added, connected or homed, a point taught. Call `project()` again. |

Every call returns a promise; a refusal is an `AppError` with a `code` (`permissionDenied`,
`invalidArgument`, `conflict`…) and a message. Plugins are used only by the person at the
computer: AI clients and the remote door cannot install or call them.

## Making one

A plugin folder here holds `plugin.json` (the manifest), `index.html` (the page, with a
`<!-- SCRIPT -->` mark where the code goes), `src/main.ts` and an optional `icon.svg`.

```bash
npm run plugins
```

bundles each folder into `<folder>/dist/<name>-<version>.dxplugin` (`npm run plugins -- art`
for one). Install that file from the app's Plugins panel. In the browser preview of the app
(`npx vite`), **Install from file** offers the files built here.

Tests next to the code (`src/*.test.ts`) run with the app's: `npm test`.
