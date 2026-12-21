# Milestone 986 — The background job, with the application closed, on stock Android

Issue #215 ("Rust code cannot run when no window exists") was implemented in milestone 828: a
`JobService` of frus's own, `dev.frus.FrusJobService`, starts Rust headless entry points declared
in `main!`. Its "Done when" asks for one thing more:

> An example schedules a periodic job that runs with the app closed on a device, writes a file,
> and the app shows the job's result when it is next opened.

On the Huawei test phone the closed-application case could not be shown. The system dispatched
the job, and the vendor's power manager (iAware) refused to start the service every time, even
with every vendor setting allowed. This milestone runs it on stock Android, and fixes the bug the
run found.

## The run

- **Device:** an Android 14 emulator (`system-images;android-34;default;x86_64`, no Google
  services), with 4 GB of memory. It runs on OpenGL ES with Vulkan turned off.
- **Build:** `crates/frus-background-example`, built with `frus build apk --debug`, with
  `x86_64-linux-android` put in its `build_targets` for the build only. `frus build` declares
  the service and adds its dex (`classes2.dex`, 7 KB).

1. Opened at 08:01. The log says `opened: the job ran 0 times`, then `background job "sync":
   scheduled`. As with any new periodic job, the scheduler ran it at once, in the window's
   process (`sync: run 1`).
2. Closed with Home, then `am kill`. `am force-stop` would cancel the job, so it was not used.
   No process was left. `dumpsys jobscheduler` lists the job: `PERIODIC: interval=+15m0s0ms`,
   `PERSISTED`, extras `{frus.entry=sync}`.
3. **With the application closed**, at 08:30:08 the system started a process for the service
   only, with no activity, and the job ran:

   ```
   ActivityManager: Start proc 5111:com.frus.background/u0a141 for service {com.frus.background/dev.frus.FrusJobService}
   frus_shell::headless: background job "sync": running
   frus_background_example: sync: run 3, at 08:30:08 UTC
   frus_shell::headless: background job "sync": done
   ```

   Run 2 had come from a tap on the launcher icon during the test, which reopened the window,
   so it does not count as a closed-application run.
4. Opened again: the window shows "Runs so far: 3" and "run 3, at 08:30:08 UTC". That is the
   file the job wrote while the application was closed, and the count it kept in the shared
   preferences.

## The bug the run found

On a cold start of the window, the example logged `opened: the job ran 1 times; last: nothing
yet`. The count was right, but the job's file was there and was not found.

- The example reads the file from `frus::app_data_dir()` in `app()`, while `main!` makes the
  application.
- On Android, `app_data_dir` answers from a folder the shell records in `run_android`. That is
  after the application is made, so during `app()` it answered `None`.
- The preferences were fine: `main!` records their folder in `__android_started`, before it
  makes the application.

`storage::android::record`, which `__android_started` calls, now records the folder for
`app_data_dir` too. Installed over the previous build, closed and opened cold, the window
logged `opened: the job ran 3 times; last: run 3, at 08:30:08 UTC`. The job was still
scheduled after the update.

The run in step 4 did not show the bug, because the window opened in the process the job had
left running, where the job's start had already recorded the folder.

## Checked

- The run above, end to end, on the emulator.
- `cargo clippy -p frus-shell --target x86_64-linux-android --no-deps -D warnings`: clean.
