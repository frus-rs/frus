# Milestone 886 — A hot-reload web run follows the plugins' declarations and scripts

Part of #216. J882 made a plugin's stubs follow its declaration during a hot-reload run on the
desktop and on Android, and left the web out (its notes: "the web hot run does not watch the
declarations"). Looking at it showed a second gap: the web run copies the plugins' scripts into
the folder it serves them from once, when it starts. A script saved during the run was not
served again, so even `R`, which reloads the page, ran the old one; only quitting and running
again did.

## Objective

During `frus run -d web` (or `-d web-server`) with hot reload, as on the other devices:

- a declaration saved has its stubs written again within a second, and the run says so;
- since a script is not compiled, the run also says which methods or events the plugin's web
  script does not mention now (the check `frus build` makes, J864);
- a script saved is served in its new form at once, said, and `R` reloads the page with it.

## Design

`run_web_hot` reads the plugins once, as the other hot runs do (`plugins::load` for the web
target), and from them the page's tags and files (`web::page_of`), instead of reading them inside
`plugin_scripts`. Two watches join the loop, checked once a second:

- `DeclarationWatch` (J882), over the plugins whose sources are the developer's. Its
  `Rewritten` now carries `missing_in_script`: after the stubs are written, the names the web
  script does not mention (`declare::missing_in_scripts`), warned about. The message asks for no
  `R`: the web's stub is a TypeScript declaration, which no page runs.
- `plugins::hot::WebScripts`, which places the page's files where they are served when the run
  starts and, at each check, copies again those whose size or time changed, each said with
  `web_script_message`: the page is served the new one, `R` reloads the page with it (a patch
  carries the application's Rust, not a plugin's script). Unlike the native watch, which speaks
  once per plugin, every save is copied and said: each one changes what the page gets.

A change to a plugin's table (a new script) still needs the run to start again: the page's
`<head>` is written by the server when it starts.

## Alternatives weighed

- **Reloading the page by itself when a script changes.** It would run the new script without a
  key, but a reload starts every state afresh; the developer chooses when, with `R`, as for a
  plugin's Java or Swift.
- **Serving the scripts from the plugin's folder rather than a copy.** No copy to keep current,
  but the page's address of a script (`frus-plugins/<plugin>/<path>`) maps to a plugin by name,
  and the server would need a mount per plugin; `frus build web` makes the same copy, so the run
  serves what the build would ship.

## Tests

`frus-cli`: `plugins::hot::tests::a_web_run_serves_a_changed_script_and_tells_what_it_lacks`:
the script placed where the page asks for it, nothing copied when nothing changed, a save copied
and said, a second save too; a call added to the declaration writes the TypeScript stub again
(`pong(args: { times: number })`), names the method the script lacks, and asks for no `R`.

## Evidence

`frus run -d web-server` (hot reload) of `battery_app` with `battery_plugin` (a web side:
`web/battery_plugin.js`, handler `BatteryPluginWeb`), from this branch's CLI:

- The page at `http://localhost:54751/` carries `<script
  src="./frus-plugins/battery_plugin/web/battery_plugin.js">`.
- A comment added to the script and saved: "battery_plugin.js of battery_plugin changed: the
  page is served the new one. A patch carries the application's Rust, not a plugin's script: `R`
  reloads the page with it.", and `curl` of the script's address returned the new line.
- A call added to the declaration (`async fn power_saving() -> bool;`) and saved: "The
  declaration `BatteryPluginApi` of battery_plugin changed: frus wrote BatteryPluginApi.java
  (Android), BatteryPluginApi.swift (iOS and macOS), BatteryPluginApi.d.ts (the web) again.",
  then the warning "the web script of battery_plugin does not mention the method
  `power_saving`, which the declaration `BatteryPluginApi` has"; the TypeScript stub held
  `power_saving(args: null): boolean | Promise<boolean>;`.

## What is left

- A plugin's table changed during a web run (a script added) needs the run to start again.
