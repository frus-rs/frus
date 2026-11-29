# Milestone 859 — `frus mcp` offers resources, prompts and progress; a cancelled reload abandons its rebuild

What milestone 854 left undone (L-043, L-053): `frus mcp` offered tools only, said nothing while
a long call waited, and a cancelled `hot_reload` stopped waiting but not the rebuild it had
asked for; the process-tree kill of 854 was tested on Linux only; and on the overlay side no test
opened the bar over a text selection with a reader of a scoped model in it, and the cost of
preparing open overlays every frame was unmeasured.

## 1. Resources, prompts and progress

The server announces the versions it did (2025-11-25 first, down to 2024-11-05); everything
added here is in each of them (the `title` fields and the progress `message` are 2025 additions
that older clients ignore). `initialize` now announces `resources` (`subscribe: false`,
`listChanged: false`) and `prompts` (`listChanged: false`) beside `tools`.

### Resources

Chosen for what an agent cannot get as easily by itself:

| URI | What | Why |
| --- | --- | --- |
| `frus://app/widget-tree` | the running app's widgets, as `get_widget_tree` writes them | a client can attach it to the conversation without a tool call |
| `frus://app/logs` | the last 200 lines of the run's log | same |
| `frus://app/screenshot` | a PNG blob, 1024 px at most | same |
| `frus://project` | package, version, platforms it is made for, the frus version locked in `Cargo.lock`, build directory, the `Cargo.toml` | the facts `frus` resolves (lock file of the workspace, target directory), in one read |
| `frus://guide/<name>` | each of the 31 guides of `docs/guide/` (`README` is the index), and a template `frus://guide/{name}` | the documentation of the frus the agent works with, offline, at the installed version |

The app resources go through the same code as the tools (`call_tool`), so they attach to a run
the same way, and with no app their read is a JSON-RPC error (-32603) whose message says to
`launch_app`; one that gives nothing to read (a screenshot the application could not take)
is an error too, with what the tool said, rather than empty `contents`. An unknown URI is
-32002, as the specification asks; a read with no `uri` is -32602. A resource read may wait on
the application, so `resources/read` is served on a thread of its own like a tool's call, and
can be cancelled the same way.

**The guides are shipped inside the program.** A published crate holds only its own directory,
so `include_str!("../../docs/guide/..")` would compile in the repository and fail in
`cargo package` (CI packages `frus-cli`). They are copied into `crates/frus-cli/guides/` and
listed in `guides.rs`; a test (`the_copies_are_the_guides_of_the_repository`) fails, saying
what to copy, when a guide changes without its copy or a guide is added. 330 KB of text in a
program of several megabytes. Rejected: reading them from the frus sources the project depends
on (a registry crate does not ship `docs/`), or fetching them (`frus` has no HTTP client and an
agent can fetch a URL itself).

Not a resource: the router's routes. The DevTools protocol does not expose the route table, and
reading it from the sources would be guessing; the `add_screen` prompt tells the agent where to
look instead.

### Prompts

| Prompt | Arguments | What it walks the agent through |
| --- | --- | --- |
| `diagnose_layout_overflow` | `screen` (optional) | the log's overflow warning and the striped edge (their exact words), the tree and `get_widget` to find the child that runs past, the layout guide, the usual fixes, check with a larger text size |
| `add_screen` | `name`, `path` (optional; `Order details` makes `/order-details`) | the navigation guide, the app's own layout, a `GoRoute` in its `GoRouter`, a way in, hot reload or restart, check, a test |
| `fix_build_errors` | | located errors from `get_logs`, first error first, the guides rather than guessed names, `hot_reload` until it builds |
| `check_ui_change` | `change` | reach the place by what is on screen, check words, sizes, a screenshot, then dark mode and text scale |

`prompts/get` answers one user message; an unknown prompt or a missing required argument is
-32602.

### Progress

When a request carries `_meta.progressToken` (a string or a number), its thread sends
`notifications/progress` with that token, a `progress` that grows by one each time, and a
`message`, never after the request is cancelled and always before its answer:

- `launch_app`: "Building and starting <id>", then the newest line of the run (cargo's
  `Compiling …`, frus's own messages), at most twice a second, each line once, and when the
  wait is over, the newest line not said yet, before the answer (CI's Linux machine built the
  stdio test's application in less than the first half second, and the client heard only
  that the build had begun);
- `hot_reload`, `hot_restart`, `app_status` with `wait_seconds`: the same while they wait;
- `run_tests`, `analyze`: "Running frus test", then the newest line `frus test` or
  `frus analyze` wrote (their output is now read line by line instead of to its end).

No total is given: a build does not know how many lines it will write.

## 2. A cancelled `hot_reload` abandons its rebuild

`hot_reload` and `hot_restart` send `frus run` the machine command `app.restart`; without hot
reload (`--no-hot`, a release, the web, Android without the engine) its loop then rebuilds while
the application keeps running, and reads no other key until the build is over. So nothing sent
on standard input could reach it while it built: the cancellation had to be acted on where the
commands are read.

- **`app.abandon`**, a new machine command, is handled on the thread that reads the commands,
  at once: it abandons the rebuild a restart asked for, under way or about to begin, and
  answers whether there was one (`cargo::abandon`).
- **The rebuild is scoped** (`cargo::rebuilding`): the desktop's, the web's and Android's
  restart branches run their build inside it. Every build it waits for through
  `wait_or_cancel` (cargo, cargo-apk, the tools `cargo::run` starts) is stopped when it is
  abandoned, and it returns `ABANDONED`; the branch says "Reload abandoned: the build was
  stopped and the running application is left as it was" instead of a failure, and the
  application is not touched.
- **A cancellation that arrives before the rebuild begins** (the command was read, the loop
  has not taken the key yet) is kept: `app.restart` marks a restart as pending, and a rebuild
  that begins with the abandon already asked for returns at once. One that arrives when no
  restart is pending changes nothing, so it cannot abandon a later rebuild. Under hot reload
  the loop handles `r` and `R` without a rebuild and clears the pending restart
  (`cargo::restart_handled`), so an abandon then answers that there was nothing to abandon.
- **Only the build is abandoned.** Android's restart builds the package, then kills the
  application and installs the new one; `cargo::rebuilt` marks the end of the build: a
  rebuild abandoned before it stops there, and an abandon arriving during the install
  answers that there was nothing to abandon, instead of saying the application was left as
  it was when it is being replaced.
- `frus mcp` sends `app.abandon` when a `hot_reload` or `hot_restart` of a launched run is
  cancelled. With hot reload there is nothing to abandon: a save is patched in by itself, and
  `r` is not a rebuild; a `hot_restart` there restarts the engine, whose build is the new run.

**A stopped build left its build scripts running on Linux and macOS.** With the abandon in
place the test passed on Windows and failed under WSL: the build script outlived the abandoned
rebuild. `cargo::stop_tree`, which ends a build for `q` (milestone 791) and now for an abandon,
interrupted cargo alone with `SIGINT` outside Windows, on the belief that cargo "stops its
compilers itself", as a Ctrl+C would. A Ctrl+C is sent by the terminal to the whole foreground
process group; cargo, interrupted alone, exits and its build scripts and compilers are
reparented and go on. So `q` pressed during a build had always left them running on Linux and
macOS. `stop_tree` now ends the tree as `frus mcp` ends a run (`process::kill_tree`: frozen from
the top, every process killed); Windows keeps `taskkill /T`, which it already was.

### How it was tested

`a_cancelled_hot_reload_abandons_the_rebuild_and_keeps_the_app` (`tests/mcp_stdio.rs`): a plain
program launched as a release with `--no-hot` (a release has no DevTools to wait for), whose
build script sleeps five minutes once a file `slow` exists. The launch is asked for its progress
and must report "Building and starting" and at least one line more. Then `slow` is written,
`hot_reload` called, and once the build script has written its process id, the reload is
cancelled: the build script must be gone within 30 seconds, the reload never answered,
`app_status` must still say the app runs, and `get_logs` must hold "Reload abandoned".

Before the change (the server not sending `app.abandon`, everything else the same), it fails on
Windows: the build script is still running 30 seconds after the cancellation. Under WSL it
failed the same way with the abandon sent, until `stop_tree` ended the whole tree (above).

`run_tests_reports_its_progress`: `run_tests` with a token on a throwaway crate whose test
sleeps two seconds: the first notification is "Running frus test", there are more, their
`progress` grows, and a later call without a token sends none.
`resources_and_prompts_are_served`: the list, the template, a guide read as markdown, the
project, -32002 for an unknown resource, the "launch_app" hint with no app, the prompts listed,
`add_screen` with its path made from the name, and -32602 for a missing argument. A unit test
reads back every guide listed and every prompt.

## 3. The process tree on macOS

`kill_tree` (milestone 854) moved to `process.rs`, unchanged in what it runs. Read against the
BSD sources macOS ships (`shell_cmds/kill/kill.c`, `adv_cmds/pkill/pkill.c`):

- `kill -s NAME`: the BSD `kill` takes `-s` and a signal name (`signame_to_signum`, with or
  without `SIG`), then **skips one `--`** (`if (argc > 0 && strncmp(*argv, "--", 2) == 0)`),
  then reads every argument with `strtol`, so `-1234` is the process group 1234. The same
  command line as procps-ng's, which needs the `--` (milestone 843).
- `pgrep -P PID`: `-P` sets a criterion of its own, so no pattern is needed (`if (!criteria)
  usage()`); matches are written one a line (`delim = "\n"`). macOS's leaves out `pgrep` and
  its ancestors (unless `-a`), which are never in a tree this program started.
- `SIGSTOP` and `SIGKILL` are sent by name, so their numbers (17 and 9 on macOS, 19 and 9 on
  Linux) do not matter; a stopped process takes `SIGKILL`.

So nothing in it changes for macOS. What was missing was a test that runs there:
`a_tree_is_ended_whole_with_a_group_leader_inside` (`process.rs`, Unix only, so CI runs it on
Linux and macOS) starts a shell, its child, and a grandchild made the leader of its own process
group (`perl -e 'setpgrp(0, 0); exec …'`, as the hot-reload engine leads one), checks the
groups, kills the tree, and checks that none of the three is left (a zombie counts as gone).

The stdio tests (5) and the tree test were run on Windows and under WSL (Linux): all pass.

## 4. Overlays: the selection bar, and what preparing them costs

### The selection bar

`the_selection_bar_sees_the_page` (`frus-shell/src/overlay_scope_tests.rs`): a hold on the words
of a selection area selects one and opens the bar; the bar holds a reader of the cart in scope
and a button that adds to it. The reader shows the page's cart (0), not the application's (100);
a change to the cart from outside builds it again, once; the button changes the page's cart,
which the page shows. The public `SelectionArea::selection_toolbar` takes a list of items
(words and messages, no widget), so the bar with a component in it is what an application gets
by implementing `Widget::area_toolbar` itself, which the test does.

### The cost

`frus-widgets/src/ui/overlay_cost_tests.rs` times `build_deferred_at` in `process_overlays`
(a timer compiled in tests only) against the whole frame (the build walk, then `build_ui`),
with a dialog open whose panel holds N rows, each a component reading the model in scope,
keeping a state, and showing a text and a button; 200 frames after 20 of warm-up, nothing
changing. Release build without LTO (`CARGO_PROFILE_RELEASE_LTO=off`, 16 codegen units: the
workspace's fat LTO took over an hour to build the test on a machine shared with other
builds), Windows, the machine busy, so the absolute numbers are high and only the share is
to be read:

| Rows | Frame | Preparation | Share |
| --- | --- | --- | --- |
| 10 | 3.08 ms | 0.81 ms | 26% |
| 100 | 8.32 ms | 2.84 ms | 34% |
| 300 | 25.1 ms | 7.99 ms | 32% |

**It shows up: about a third of the frame.** Nothing is built again (no row is), but every
node is walked with the scopes a build installs, and a `Button` answers `theme_override`
with a copy of the whole theme (11.5 KB, milestone 836), asked twice per node
by the walk (`expand_scoped`, then the walk itself). The page's own build walk costs the
same per node, but it runs only on the frames that rebuild; the overlays' ran on every frame
the overlay was drawn, an animation's or a scroll's included.

### Prepared on the frames that rebuild

Every build of the tree begins with `StateStore::begin_build`, and only a frame that began one
sweeps the states nobody reached at its end. So between two rebuilds nothing in the tree is
built and nothing is swept, and an overlay prepared since the last rebuild began has nothing
to prepare. `StateStore::overlay_needs_build(id, content)` keeps the overlays prepared since
then, by identity and the address of their content, cleared by `begin_build`:

- a frame that rebuilds prepares every open overlay, as before (whatever changed is built, and
  every state the overlay holds is reached before the sweep);
- a frame that only lays out prepares only content it has not prepared since the last rebuild
  began: a bar opened by a press, a menu's content built on demand, have another address;
- a store no rebuild ever began in (a tree laid out by hand, as many tests do) prepares
  everything, every time;
- **content that holds anything never built is prepared**, whatever its address
  (`Widget::awaits_build`, answered by a component and a `ThemeBuilder` not built yet, and
  forwarded by the transparent wrappers). Content can be made again at the address the
  prepared one had with no rebuild between: a list builds its rows every frame, and an open
  overlay in a row is new each time; a bar closed and opened again may land where the last
  one was. Skipped, its components would have been read unbuilt (a panic in a debug build,
  an empty fingerprint in a release one). The check reads only children, building nothing,
  and stops at the first node that awaits its build.

Measured again after the change, on the branch merged with master (milestone 857 had made the
rest of the frame much cheaper: what was not built is no longer walked to be checked), same
build, the machine quieter, so these numbers are not to be compared with the table above
row by row:

| Rows | Frame that rebuilds | Its preparation | Frame that only lays out | Its preparation |
| --- | --- | --- | --- | --- |
| 10 | 80 us | 56 us (71%) | 21 us | 0 |
| 100 | 731 us | 611 us (84%) | 179 us | 0 |
| 300 | 2112 us | 1822 us (86%) | 296 us | 0 |

A frame that only lays out (an animation, a scroll, the pointer) no longer pays anything for
the open dialog. A frame that rebuilds still walks it whole, and since milestone 857 that walk
is most of such a frame: the walk of a prepared overlay is not yet given what milestone 857
gave the page (see "Not done").

`an_open_overlay_is_prepared_on_the_frames_that_rebuild` checks the rule and that nothing is
lost by it: a rebuild prepares the overlay, five frames that only lay out do not and build
nothing, then a change of the model is built at the next rebuild, in the overlay, by the three
readers, each finding the state it made at first (not swept meanwhile). The selection-bar test
opens its bar on a frame that may not rebuild, which is the case of content prepared on its
first frame; every overlay test of milestone 854 passes, through the shell's frame.
`fresh_content_at_the_address_of_prepared_content_is_built` replaces an open panel's reader
by a new one between two frames that only lay out, the panel staying at its address: the
second frame prepares it, builds the reader once, and shows what it reads.

## Checks

`cargo fmt --all`; `cargo clippy --workspace --all-targets -- -D warnings`, before and after
merging master (milestones 857 and 858); the tests of frus-cli (259 unit tests, the 5 stdio
tests), frus-widgets (2662) and frus-shell (709); `cargo clippy -p frus-shell --target
aarch64-linux-android --no-deps -- -D warnings`; `cargo doc --workspace --no-deps` with
`-D warnings`. Under WSL (Linux): the process, cargo and keys unit tests and the stdio tests.
The overlay change paints nothing differently, and the goldens were not run.

## Not done

- **No resource subscriptions** (`resources/subscribe`, `notifications/resources/updated`):
  the app's resources are read when asked. An agent polls with `get_logs since` already.
- **No routes resource**: the DevTools protocol does not give the router's table.
- **A `hot_restart` with hot reload on is not abandoned**: it restarts the engine, and the old
  application is gone before the new build begins, so there is nothing to keep.
- **Several devices**: `frus run -d all --machine` relays every command, `app.abandon`
  included, to the runs it names (each run abandons its own rebuild), but answers that it sent
  it, not whether a rebuild was abandoned. The terminal's `-d all` has no key for it, as one
  device's terminal has none. `frus mcp` launches each device as a run of its own, so it does
  not go through either.
- **Android's reload** sends the application to the background before installing (to save its
  states); an abandoned reload leaves it there.
- **A rebuild still walks every open overlay whole**: a rebuild of the page, for one reader's
  change, walks the dialog's every node with the scopes a build installs. Skipping the
  overlay's components that were not built, as milestone 857 does for the page's layout, is
  the next step.
- **macOS**: the tree test and the stdio tests run on CI's macOS; no Mac was used here.
