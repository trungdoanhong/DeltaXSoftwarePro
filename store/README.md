# The plugin store

The list of plugins Delta X Software Pro offers in its Plugins panel → Store. The app reads
`index.json` here, checks `index.json.sig` against the store's key built into the app, and
installs a plugin only if its file is the one the list names (SHA-256 and size).

- `store.json`: what is in the store, by hand: each reviewed plugin with its tier
  (`official` or `reviewed`), and the plugins withdrawn, with why.
- `plugins/`: the reviewed files, `<id>-<version>.dxplugin`.
- `index.json`: written by `npm run store` from the two above. Never edit it by hand.
- `index.json.sig`: its signature, made with the store's key.

How a plugin gets here, how it is reviewed and how one is withdrawn:
[plugins/README.md](../plugins/README.md#the-store).
