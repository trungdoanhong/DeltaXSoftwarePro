# Delta X Software Pro plugin starter kit

Make your own plugin for [Delta X Software Pro](https://github.com/trungdoanhong/DeltaXSoftwarePro):
a page in the app that turns what you need (a pattern, a tray, a path, a test) into taught
points and GScript programs you read and run. This kit is all you need: no copy of the app.
It is made to be used with an AI assistant (Claude Code, Codex, Cursor…), and works just as
well by hand.

## Get the kit

```bash
npx degit trungdoanhong/DeltaXSoftwarePro/plugins/starter my-plugin
cd my-plugin
npm install
```

(Or download the repository as a ZIP from GitHub and copy its `plugins/starter` folder.)
You need [Node.js](https://nodejs.org) 22.12 or newer.

## Make it with an AI assistant

Open the folder in your assistant and say what you want, for example:

> Make this into a plugin that fills a tray: I teach three corners, give rows and columns,
> and it writes a program that picks from the point `Pick` and places a part in every place.
> Follow AGENTS.md, try it in the stand-in app, and tell me what you tried.

The assistant reads `AGENTS.md` (Claude Code reads it through `CLAUDE.md`): the rules of a
plugin, the calls to the app, how programs must be written, and how to try the plugin in
the stand-in app.

## Try it

```bash
npm run dev
```

Open <http://localhost:5199>: your plugin runs in a stand-in for the app, sealed as in the
app, on a sample project (`dev/project.json`). It is built again when you save a file. The
side panel shows the robots (change them to see how the page copes), the programs it saved
with the app's GScript check, every call it made and what it keeps.
Another port: `PORT=5300 npm run dev`.

## Build and install

```bash
npm run check   # what the app would refuse
npm run build   # dist/<name>-<version>.dxplugin
```

In Delta X Software Pro: **Plugins → Install from file…**, then open it. Try the programs
it writes on a **simulated robot** first (the app's simulator), then on your machine.

## Share it

Send the `.dxplugin` file to others, or ask for it to be added to the app's plugin store:
see [How to get a plugin into the store](https://github.com/trungdoanhong/DeltaXSoftwarePro/blob/main/plugins/README.md#the-store).

## What is here

| | |
|---|---|
| `plugin.json`, `index.html`, `src/`, `icon.svg` | The example plugin, *Square path*: change it into yours. |
| `AGENTS.md`, `CLAUDE.md` | The guide for AI assistants (and for you). |
| `GSCRIPT.md` | The GScript reference. |
| `sdk/` | The calls to the app. |
| `scripts/` | `dev`, `check`, `build`. |
| `dev/` | The stand-in app and its sample project. |
