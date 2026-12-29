// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 KalybosPro <kalyboskokou1@gmail.com>

//! `frus`, the command-line tool:
//!
//! ```text
//! frus create my_app        # a new application
//! frus devices              # what it can run on, now
//! frus run -d <device>      # build it, start it there, show its log
//! frus build apk|web|desktop
//! ```
//!
//! It drives the tools an application already uses — cargo, cargo-apk, adb, wasm-bindgen — and
//! adds no build system of its own: everything it does can be done by hand.

mod analyze;
mod android_activity;
mod android_billing;
mod android_google;
mod android_jobs;
mod android_pack;
mod android_sms;
mod app_links;
mod build;
mod bundle;
mod cargo;
mod clean;
mod config_changes;
mod create;
mod daemon;
mod dev_profile;
mod devices;
mod devlink;
mod devtools;
mod doctor;
mod dotenv;
mod emulators;
mod env;
mod env_crypto;
mod env_package;
mod fonts;
mod google_services;
mod guides;
mod hot;
mod installer;
mod json;
mod keys;
mod locate;
mod maven;
mod mcp;
mod pagetext;
mod permissions;
mod platforms;
mod plugins;
mod png;
mod prefetch;
mod process;
mod project;
mod report;
mod run;
mod serve;
mod sessions;
mod setup;
mod shared_build;
mod size;
mod sms_hash;
mod socket;
mod template;
mod testing;
mod variant;
mod warm;
mod windows_package;

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use create::{Created, Git, Options, DEFAULT_ORG};

const USAGE: &str = "\
frus — the frus command-line tool

Usage:
  frus                                in a terminal: the workbench, one screen for the devices,
                                      runs with their log and hot reload, builds, the doctor
  frus create <directory> [options]   start a new application
  frus devices                        list what the application can run on
  frus run [options] [-- <args>]      build it, start it on a device, show its log
  frus build <target> [options]       build what you ship: apk, appbundle, web, desktop,
                                      installer; in release
  frus precache [desktop|web]         install the hot-reload engine and compile what every
                                      application shares now, not at the first run
  frus doctor [-v] [--fix]            what this machine has for frus, and what it lacks
  frus emulators [--launch <id>|--create]  the emulators: list, start, make
  frus clean [--shared]               delete the application's builds; --shared, the
                                      compiled dependencies all applications share
  frus test [<filter>] [-v] [--flavor <name>]  the tests, said briefly: a summary, each failure at its place
  frus analyze [--fix]                clippy and rustfmt, everything to fix listed together
  frus size <target|file>             what the shipped binary is made of, crate by crate
  frus fonts [--locale <tag>]         what a release build keeps of the fonts, and what they weigh
  frus plugins [<platform>]           the plugins in the application's graph, and what they add
  frus plugins stubs [--check]        a plugin's Java, Swift and TypeScript base, from its declaration
  frus env <init|build|check|…>       the .env files: example, typed crate, checks, encryption
  frus sms-hash [--release]           the hash an SMS ends with for sms_code::retrieve (Android)
  frus daemon                         JSON lines for an editor: devices, as they come and go
  frus mcp                            an MCP server: AI agents run, inspect and drive the application
  frus help [<command>]               print this, or a command's options
  frus --version                      print the version
";

const RUN_USAGE: &str = "\
frus run — build the application, start it on a device, and show its log here

Usage:
  frus run [options] [-- <args for the application>]

Run from the application's directory. Its log follows in this terminal, on every
platform: the desktop's output, Android's logcat, the browser's console.

Options:
  -d, --device <device>    where to run: a device's id or name from `frus devices`,
                           or `android`, `web`, `desktop` (default: this computer).
                           Given more than once, or `all` (this computer and every
                           connected phone), it runs on each at once: one build per
                           platform, every log here with its device in front, and
                           every key (r, R, q…) for all of them
      --release            a release build (default: debug)
      --profile            optimised as a release is, the frames timed and the symbols
                           kept: to measure performance; no hot reload
      --flavor <name>      a flavor the application declares in its Cargo.toml
                           ([package.metadata.frus.flavors.<name>]): its name, id,
                           resources, features and defines; `frus::flavor()` in code
      --define <KEY=VALUE> a value for the code, read by `frus::define!`; repeatable
      --define-from-file <file>
                           every KEY=VALUE of a .env file, or of a JSON object
      --build-name <x.y.z> the version people see (default: Cargo.toml's)
      --build-number <n>   the number stores order releases by: Android's version code
                           (default: the version's +n, or one derived from it)
      --port <port>        the port the web build is served on (default: 8080)
      --no-hot             restart to reload (`r`) instead of patching the running
                           application; hot reload is the default for a debug build
                           (desktop, web, Android): each saved change is patched in,
                           every state kept (its engine is installed the first time)
      --hot                hot reload even with --release, and an error rather than
                           restarts where it cannot run
      --web                with a simulated device (`-d iphone-15`): in a browser
                           instead of a desktop window
      --machine            JSON lines for an editor instead of text (see `frus daemon`)
  -h, --help               print this

Examples:
  frus run
  frus run --no-hot
  frus run -d android
  frus run -d edge --release
  frus run -d iphone-15
  frus run -d iphone-15 --web
  frus run --flavor dev --define API_URL=http://localhost:3000
  frus run -d android --profile
  frus run -d all
  frus run -d windows -d android -d edge
";

const MCP_USAGE: &str = "frus mcp — a Model Context Protocol server for AI coding agents

Usage:
  frus mcp

An agent's client starts it and talks to it on standard input and output. Its tools
start the application (`frus run`) or attach to one that runs, read its widget tree
and log, tap, scroll, type, take screenshots, hot reload after an edit, run the tests.
Add it to a project with a `.mcp.json` (`frus create` writes one):

  {\"mcpServers\": {\"frus\": {\"command\": \"frus\", \"args\": [\"mcp\"]}}}
";

const EMULATORS_USAGE: &str = "\
frus emulators — the emulators that can be started, starting one, making one

Usage:
  frus emulators                          list them
  frus emulators --launch <id> [--cold]   start one (--cold: without its saved state)
  frus emulators --create [--name <name>] make an Android emulator, installing what it
                                          needs (a system image if none is there)
";

const DOCTOR_USAGE: &str = "\
frus doctor — what this machine has for building frus applications, and what it lacks

Usage:
  frus doctor [options]

Looks at Rust and its targets, what the desktop build needs, the Android SDK and its
tools, the web build, the hot-reload engine, iOS, VS Code and the devices. Changes
nothing unless --fix is given.

Options:
  -v, --verbose            everything that was found, not only what is wrong
      --fix                install what is missing (Rust targets, the Android SDK and
                           its tools, cargo-apk, the hot-reload engine)
      --machine            JSON, for an editor
  -h, --help               print this
";

const BUILD_USAGE: &str = "\
frus build — build what you ship, for one platform

Usage:
  frus build <target> [options]

Targets:
  apk        the Android package (cargo-apk; a release needs a signing key)
  appbundle  the Android App Bundle (.aab) a store takes, signed with the release key
  web        the application compiled into web/pkg/, and the site to deploy (a copy of
             web/ with the first screen's text) in target/frus-web/<package>/
  desktop    the program for this computer (also: windows, linux, macos)
  installer  the program in this system's installer: a setup program (Windows),
             a .deb (Linux), a disk image (macOS); others with --format

Options:
      --release            a release build (the default)
      --profile            optimised, the frames timed and the symbols kept
      --debug              a debug build
      --split-per-abi      with apk: one APK per processor, each smaller
      --format <kind>      with installer: nsis or msix (Windows), deb, rpm or
                           appimage (Linux), dmg (macOS)
      --flavor <name>      a flavor the application declares in its Cargo.toml
                           ([package.metadata.frus.flavors.<name>]): its name, id,
                           resources, features and defines; `frus::flavor()` in code
      --define <KEY=VALUE> a value for the code, read by `frus::define!`; repeatable
      --define-from-file <file>
                           every KEY=VALUE of a .env file, or of a JSON object
      --build-name <x.y.z> the version people see (default: Cargo.toml's)
      --build-number <n>   the number stores order releases by: Android's version code
                           (default: the version's +n, or one derived from it)
      --analyze-size       what the release binary is made of, crate by crate, and the
                           fonts and assets inside it: a table here, the whole as JSON
                           (see `frus help size`)
      --compare <json>     with --analyze-size: what changed since that analysis
      --no-font-subset     embed the fonts whole; a release build otherwise keeps of
                           each the characters the application can show (Latin, the
                           scripts of its languages, the text of its sources; more in
                           [package.metadata.frus.fonts], see `frus help fonts`)
      --no-page-text       with web: do not write the page's text into the site; a
                           build otherwise runs the page in Chrome or Edge, with no
                           window, and writes the first screen's text into index.html
                           (and, with path addresses, each route's into a page of its
                           own) for search engines and link previews
  -h, --help               print this

Examples:
  frus build apk --split-per-abi
  frus build appbundle --flavor prod --build-name 1.4.0 --build-number 23
  frus build installer
  frus build installer --format msix
  frus build apk --analyze-size
";

const SIZE_USAGE: &str = "\
frus size — what the shipped binary is made of

Usage:
  frus size <apk|web|desktop> [--compare <json>]   build it with symbols, then measure
  frus size <file> [--compare <json>]              measure a binary already built:
                                                   a .so, a .wasm, an .exe with its .map

The release is built again with its symbols kept, in target/frus-size/ (the build you
ship is left as it is), and each byte of code and read-only data is put down to the
crate it comes from. The fonts frus bundles and the files of assets/ found inside are
listed with their sizes. The whole analysis is written to target/frus-size/<platform>-NN.json;
`--compare` with an earlier one says what grew and what shrank.

`frus build <target> --analyze-size` is the same as `frus size <target>`.
How to make an application smaller: the guide's \"Shipping\" (docs/getting-started.md).

Examples:
  frus size desktop
  frus build apk --analyze-size
  frus size web --compare target/frus-size/web-01.json
";

const PLUGINS_USAGE: &str = "\
frus plugins — the plugins in the application's dependency graph, and what they add

Usage:
  frus plugins [android|ios|macos|web|windows|linux]
  frus plugins stubs [--check]

A plugin is a crate that declares, in its Cargo.toml, what the platform's package needs
beside its Rust: [package.metadata.frus.plugin.android] (permissions, manifest entries,
Java, Kotlin, dex, jars), .apple / .ios / .macos (Info.plist keys, entitlements, Swift,
Objective-C, frameworks), .web (scripts), .windows / .linux (files beside the program),
and on each a handler: the native entry point that answers the plugin's calls.
The application can declare the same table for its own native code.

This lists every package of the graph built for the platform (default: android) that
declares something for it, then what the build merges: the manifest entries (with each
handler's meta-data), the Info.plist keys and the entitlements, the page's scripts, or the
files placed beside the program. Two plugins that declare one thing differently are
reported here as they would stop the build.

`frus plugins stubs`, in a plugin's folder, reads its `#[frus::plugin]` trait (the calls
and events it declares once, with their types) and writes each native side's typed base
from it: a Java class the Android handler extends, a Swift protocol and dispatch for the
Apple handler, a TypeScript declaration of the web handler. A method the declaration has
and a side lacks is then a compile error. `--check` writes nothing and fails when a stub
is out of date; `frus build` and `frus run` warn about it.
";

const FONTS_USAGE: &str = "\
frus fonts — what a release build keeps of the fonts, and what they weigh

Usage:
  frus fonts [--locale <tag>]...

`frus build` in release (or --profile) cuts every font embedded with
`frus::fonts::include_font!`, frus's bundled faces included, down to the characters the
application can show:

  - Latin, whole (Vietnamese too), with punctuation, currency signs and symbols;
  - the scripts of its languages: those the manifest lists, those its code names
    (`Locale::new(\"ar\")`), and the widgets' own (en, fr, de, es, ja, th, vi);
  - the symbols the widgets draw (the stepper's minus, arrows, check marks);
  - every character written in its sources' strings, an icon font's code points included.

A character outside them is drawn as a box, and the log names it once. The manifest adds
to them, or turns the cut off:

  [package.metadata.frus.fonts]
  locales = [\"ar\", \"el\"]            # their scripts are kept
  ranges = [\"U+2600-26FF\"]          # code points, one or a range
  text = \"★☆\"                      # characters, written out
  keep = [\"assets/fonts/Icons.ttf\"] # these fonts stay whole
  features = [\"ss01\"]               # OpenType features asked for outside font_feature()
  subset = false                     # every font stays whole

The features a shaper applies by itself are kept, and every one the code names with
`.font_feature(\"tnum\", 1)`; `features = [\"*\"]` keeps them all.

`frus build --no-font-subset` keeps them whole for one build. A debug build never cuts.

Options:
      --locale <tag>       a language to keep besides the manifest's (repeatable)
  -h, --help               print this
";

const ENV_USAGE: &str = "frus env — the application's .env files and the keys its code reads

Usage:
  frus env init
  frus env build [--output-dir <name>] [--all-flavors | --one-flavor] [--env-file <file>…]
                 [--no-encrypt]
  frus env check [--flavor <name>] [--define <KEY=VALUE>] [--define-from-file <file>]
  frus env encrypt [<file>…] [--password <password>] [--output <file>]
  frus env decrypt [<file>…] [--password <password>] [--output <file>] [--force]

A build reads .env, then .env.<flavor> (.env.dev or .env.development, .env.prod or
.env.production, .env.staging, .env.stage or .env.stg), each as its encrypted copy
.env.<flavor>.encrypted when the plain file is not there.

`frus env init` writes .env.example: the keys of the #[frus::env] structs in src/ and of the
.env files, with no value, and examples of the syntax. It adds to .gitignore what keeps the
.env files out of the repository and lets the encrypted copies in. Run it again when the keys
change.

`frus env build` writes packages/env (or packages/<name>), a crate that reads every key of the
.env files: `env::get().api_url`, every value obfuscated in the binary, and `env::Flavor`, the
flavors. The application's Cargo.toml gets the dependency. Run it again when the keys change.
A binary holds its own flavor's values; --all-flavors holds every flavor's, each read with
`env::Flavor::Prod.env()` (the crate keeps the choice; --one-flavor goes back). --env-file
writes it for the flavors of the files named (.env.dev, .env.prod.encrypted). At a terminal it
then offers to encrypt the .env files; --no-encrypt does not ask.

`frus env check` gives every flavor the values its build would get (the flavor's defines,
.env, .env.<flavor>, then what the line adds) and names each required key none gives and
each value the build would refuse; it fails when there is one. Without --flavor it checks
every flavor declared in Cargo.toml, or the build without a flavor when there is none. In
CI, give what the repository leaves out:

  frus env check --flavor prod --define-from-file \"$RUNNER_TEMP/prod.env\"

`frus env encrypt` writes <file>.encrypted for each file (all the plain .env files when none
is named), with a password asked twice: PBKDF2-HMAC-SHA256 and AES-256-GCM. The plain files
stay. `frus env decrypt` writes them back (the .encrypted files when none is named), and
--force replaces a plain file that is there. The password comes from --password, from the
FRUS_ENV_PASSWORD variable (CI, an editor's runs), or is asked without being shown, three times
at most when it is wrong; --password leaves it in the shell's history. A build that reads an
encrypted file takes it from FRUS_ENV_PASSWORD, or asks it once (three times at most).
";

const DEVICES_USAGE: &str = "\
frus devices — list what the application can run on

This computer, the Android devices adb sees (USB debugging on), the browsers
installed here, and a web server any other browser can open. The id in the
second column is what `frus run -d` takes.
";

const CREATE_USAGE: &str = "\
frus create — start a new application for desktop, Android and the web

Usage:
  frus create <directory> [options]

The directory is made if it is not there. In one that has files already, only the
template's missing files are written and nothing there is changed: `frus create .`
in an application brings back what was deleted (web/, icons, the desktop binary),
keeps its manifest and code, and takes its name from its Cargo.toml.
`frus create --platforms web .` adds a platform to an application: its files, and its
section of Cargo.toml.

A new application's name is the directory's own unless --name gives one:
lowercase letters, digits, `_` and `-`.

Options:
      --name <name>        the package's name (default: the directory's name)
      --org <org>          the reverse domain the Android package starts with
                           (default: com.example; the package is <org>.<name>)
      --platforms <list>   what it is made for, comma-separated: android, web,
                           windows, macos, linux, or desktop for the three
                           (default: all of them)
      --deeplink <link>    the links that open it: a scheme of its own (`myapp`) or
                           a host whose https links it opens (`https://example.com`)
      --description <text> one line saying what it is (Cargo.toml, the web page)
      --template <kind>    app (the default), package (a library of widgets for
                           applications, with an example and tests) or plugin
                           (something the platform does, called from Rust by
                           name: a battery plugin with a side on each platform,
                           in Java, Swift, JavaScript and Rust)
      --frus-path <dir>    build against a checkout of frus, not the published crates
      --no-git             do not make the directory a git repository
      --no-fetch           do not download the dependencies and the hot-reload
                           engine now, nor compile them in the background: the
                           first run does it
  -h, --help               print this

Examples:
  frus create my_app --org com.acme
  frus create my_app --platforms android,web --deeplink myapp
  frus create .                        # in an application: restore missing files
  frus create --platforms web .        # in an application: add the web
  frus create my_widgets --template package
  frus create battery --template plugin --org com.acme
";

/// What the command line asked for.
#[derive(Debug, PartialEq, Eq)]
enum Command {
    Help,
    CreateHelp,
    RunHelp,
    BuildHelp,
    DevicesHelp,
    Version,
    Create(Options),
    Devices,
    Daemon,
    Mcp,
    McpHelp,
    /// `frus clean --shared`: the dependencies compiled for every application.
    CleanShared,
    /// `frus precache`: what the first run needs, ahead of it.
    Precache(warm::For),
    PrecacheApplication(PathBuf),
    Doctor(doctor::Options),
    DoctorHelp,
    Emulators(emulators::Action),
    EmulatorsHelp,
    Clean,
    Test {
        filter: Option<String>,
        verbose: bool,
        /// `--flavor`, `--define`, `--define-from-file` (milestone 1013).
        variant: variant::Variant,
    },
    Analyze {
        fix: bool,
    },
    Run(run::RunOptions),
    Build(build::Request),
    /// `frus build <target> --analyze-size`, `frus size` (milestone 791).
    Size(size::Options),
    SizeHelp,
    /// `frus fonts` (milestone 823).
    Fonts {
        locales: Vec<String>,
    },
    FontsHelp,
    /// `frus plugins` (milestone 862).
    Plugins(plugins::Platform),
    /// `frus plugins stubs [--check]` (milestone 864).
    PluginStubs {
        check: bool,
    },
    PluginsHelp,
    /// `frus env init|check` (milestone 966).
    Env(env::Action),
    /// `frus sms-hash [--release]` (milestone 1022).
    SmsHash {
        release: bool,
    },
    EnvHelp,
}

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    // Bare `frus`, typed in a terminal: the workbench (milestone 846). Anywhere else — a pipe,
    // a script, a terminal that cannot draw one — the usage, as before.
    if args.is_empty() {
        use std::io::IsTerminal;
        if opens_workbench(
            cfg!(feature = "workbench"),
            std::io::stdin().is_terminal() && std::io::stdout().is_terminal(),
            std::env::var("TERM").ok().as_deref(),
        ) {
            return workbench();
        }
    }
    match parse(args) {
        Ok(Command::Help) => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Command::CreateHelp) => {
            print!("{CREATE_USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Command::RunHelp) => {
            print!("{RUN_USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Command::BuildHelp) => {
            print!("{BUILD_USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Command::DevicesHelp) => {
            print!("{DEVICES_USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Command::Version) => {
            println!("frus {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Ok(Command::Devices) => {
            let found = devices::discover();
            println!("{} found:\n", plural(found.len(), "device"));
            print!("{}", devices::table(&found));
            ExitCode::SUCCESS
        }
        Ok(Command::Run(options)) => outcome(run::run(&options)),
        Ok(Command::Daemon) => outcome(daemon::daemon()),
        Ok(Command::Mcp) => outcome(mcp::mcp()),
        Ok(Command::McpHelp) => {
            print!("{MCP_USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Command::PrecacheApplication(dir)) => {
            outcome(prefetch::precache_application(&dir).map(|()| ExitCode::SUCCESS))
        }
        Ok(Command::Precache(platform)) => {
            outcome(prefetch::precache(platform).map(|()| ExitCode::SUCCESS))
        }
        Ok(Command::Doctor(options)) => doctor::doctor(options),
        Ok(Command::Emulators(action)) => outcome(emulators::emulators(action)),
        Ok(Command::Clean) => outcome(clean::clean()),
        Ok(Command::CleanShared) => outcome(clean::shared()),
        Ok(Command::Test {
            filter,
            verbose,
            variant,
        }) => outcome(testing::test(filter.as_deref(), verbose, &variant)),
        Ok(Command::Analyze { fix }) => outcome(analyze::analyze(fix)),
        Ok(Command::EmulatorsHelp) => {
            print!("{EMULATORS_USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Command::DoctorHelp) => {
            print!("{DOCTOR_USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Command::Build(request)) => outcome(build::build(request)),
        Ok(Command::Size(options)) => outcome(size::size(&options)),
        Ok(Command::Fonts { locales }) => outcome(fonts::report(&locales)),
        Ok(Command::FontsHelp) => {
            print!("{FONTS_USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Command::Plugins(platform)) => outcome(plugins::report(platform)),
        Ok(Command::PluginStubs { check }) => outcome(plugins::declare::command(check)),
        Ok(Command::PluginsHelp) => {
            print!("{PLUGINS_USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Command::Env(action)) => outcome(env::command(action)),
        Ok(Command::SmsHash { release }) => {
            outcome(sms_hash::command(release).map(|()| ExitCode::SUCCESS))
        }
        Ok(Command::EnvHelp) => {
            print!("{ENV_USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Command::SizeHelp) => {
            print!("{SIZE_USAGE}");
            ExitCode::SUCCESS
        }
        Ok(Command::Create(options)) => match create::create(&options) {
            Ok(created) => {
                // Not for an application that was there: it is only given its missing files.
                if options.fetch && !created.existing {
                    prefetch::application(&created.dir);
                }
                print!("{}", report(&created));
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("error: {error}");
                ExitCode::FAILURE
            }
        },
        Err(error) => {
            eprintln!("error: {error}\n\nRun `frus help` for the usage.");
            ExitCode::from(2)
        }
    }
}

/// Whether bare `frus` opens the workbench: when it was built in, both ends are a terminal, and
/// the terminal is not one that says it cannot move the cursor (`TERM=dumb`).
fn opens_workbench(built_in: bool, terminal: bool, term: Option<&str>) -> bool {
    built_in && terminal && term != Some("dumb")
}

/// The workbench, run until the developer leaves it: the usage instead when it cannot open.
fn workbench() -> ExitCode {
    #[cfg(feature = "workbench")]
    {
        let opened = std::env::current_exe().and_then(frus_tui::workbench);
        match opened {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!(
                    "The workbench could not open: {error}
"
                );
                print!("{USAGE}");
                ExitCode::FAILURE
            }
        }
    }
    #[cfg(not(feature = "workbench"))]
    {
        print!("{USAGE}");
        ExitCode::SUCCESS
    }
}

fn parse(args: Vec<OsString>) -> Result<Command, String> {
    let mut args = args.into_iter();
    let Some(command) = args.next() else {
        return Ok(Command::Help);
    };
    match command.to_str() {
        Some("-h" | "--help") => Ok(Command::Help),
        Some("help") => match args.next().as_ref().and_then(|a| a.to_str()) {
            None => Ok(Command::Help),
            Some("create") => Ok(Command::CreateHelp),
            Some("run") => Ok(Command::RunHelp),
            Some("build") => Ok(Command::BuildHelp),
            Some("devices") => Ok(Command::DevicesHelp),
            Some("doctor") => Ok(Command::DoctorHelp),
            Some("emulators") => Ok(Command::EmulatorsHelp),
            Some("mcp") => Ok(Command::McpHelp),
            Some("size") => Ok(Command::SizeHelp),
            Some("fonts") => Ok(Command::FontsHelp),
            Some("plugins") => Ok(Command::PluginsHelp),
            Some("env") => Ok(Command::EnvHelp),
            Some(other) => Err(format!("no command `{other}`")),
        },
        Some("-V" | "--version" | "version") => Ok(Command::Version),
        Some("create") => parse_create(args),
        Some("devices") => match args.next().as_ref().and_then(|a| a.to_str()) {
            None => Ok(Command::Devices),
            Some("-h" | "--help") => Ok(Command::DevicesHelp),
            Some(other) => Err(format!("frus devices takes no `{other}`")),
        },
        Some("run") => parse_run(args),
        Some("daemon") => Ok(Command::Daemon),
        Some("mcp") => match args.next().as_ref().and_then(|a| a.to_str()) {
            None => Ok(Command::Mcp),
            Some("-h" | "--help") => Ok(Command::McpHelp),
            Some(other) => Err(format!("frus mcp takes no `{other}`")),
        },
        Some("doctor") => parse_doctor(args),
        Some("emulators") => parse_emulators(args),
        Some("test") => {
            let mut filter = None;
            let mut verbose = false;
            let mut variant = variant::Variant::default();
            let mut args = args;
            while let Some(arg) = args.next() {
                let text = arg.to_string_lossy().into_owned();
                match text.as_str() {
                    "-v" | "--verbose" => verbose = true,
                    _ if !text.starts_with('-') && filter.is_none() => filter = Some(text),
                    _ => {
                        // The values the tests are built with, as `frus run` gives them
                        // (milestone 1013).
                        let (flag, inline) = match text.split_once('=') {
                            Some((flag, value)) if flag.starts_with("--") => {
                                (flag.to_string(), Some(value.to_string()))
                            }
                            _ => (text.clone(), None),
                        };
                        let mut value = |flag: &str| match &inline {
                            Some(value) => Ok(value.clone()),
                            None => args
                                .next()
                                .and_then(|value| value.into_string().ok())
                                .ok_or_else(|| format!("{flag} needs a value")),
                        };
                        let mut mode = None;
                        let known = variant::parse_flag(
                            &flag,
                            inline.is_some(),
                            &mut value,
                            &mut variant,
                            &mut mode,
                        )?;
                        if !known
                            || mode.is_some()
                            || variant.build_name.is_some()
                            || variant.build_number.is_some()
                        {
                            return Err(format!("frus test has no option `{flag}`"));
                        }
                    }
                }
            }
            Ok(Command::Test {
                filter,
                verbose,
                variant,
            })
        }
        Some("analyze") => match args.next().as_ref().and_then(|a| a.to_str()) {
            None => Ok(Command::Analyze { fix: false }),
            Some("--fix") => Ok(Command::Analyze { fix: true }),
            Some(other) => Err(format!("frus analyze has no option `{other}`")),
        },
        Some("precache") => match args.next().as_ref().and_then(|a| a.to_str()) {
            None | Some("desktop") => Ok(Command::Precache(warm::For::Desktop)),
            Some("web") => Ok(Command::Precache(warm::For::Web)),
            // What `frus create` starts in the background.
            Some("--application") => args
                .next()
                .map(|dir| Command::PrecacheApplication(PathBuf::from(dir)))
                .ok_or_else(|| "--application needs a directory".into()),
            Some(other) => Err(format!("frus precache takes desktop or web, not `{other}`")),
        },
        Some("clean") => match args.next().as_ref().and_then(|a| a.to_str()) {
            None => Ok(Command::Clean),
            Some("--shared") => Ok(Command::CleanShared),
            Some(other) => Err(format!("frus clean takes no `{other}`")),
        },
        Some("build") => parse_build(args),
        Some("env") => parse_env(args),
        Some("sms-hash") => match args.next().as_ref().and_then(|a| a.to_str()) {
            None => Ok(Command::SmsHash { release: false }),
            Some("--release") => Ok(Command::SmsHash { release: true }),
            Some(other) => Err(format!("frus sms-hash takes `--release`, not `{other}`")),
        },
        Some("size") => parse_size(args),
        Some("fonts") => parse_fonts(args),
        Some("plugins") => match args.next().as_ref().and_then(|a| a.to_str()) {
            None => Ok(Command::Plugins(plugins::Platform::Android)),
            Some("-h" | "--help") => Ok(Command::PluginsHelp),
            Some("stubs") => match args.next().as_ref().and_then(|a| a.to_str()) {
                None => Ok(Command::PluginStubs { check: false }),
                Some("--check") => Ok(Command::PluginStubs { check: true }),
                Some("-h" | "--help") => Ok(Command::PluginsHelp),
                Some(other) => Err(format!("frus plugins stubs takes `--check`, not `{other}`")),
            },
            Some(word) => plugins::Platform::parse(word)
                .map(Command::Plugins)
                .ok_or_else(|| {
                    format!(
                        "frus plugins takes a platform: android, ios, macos, web, windows or \
                         linux, not `{word}`"
                    )
                }),
        },
        _ => Err(format!("no command `{}`", command.to_string_lossy())),
    }
}

fn parse_emulators(args: impl Iterator<Item = OsString>) -> Result<Command, String> {
    let mut args = args.peekable();
    let mut launch = None;
    let mut cold = false;
    let mut create = false;
    let mut name = None;
    while let Some(arg) = args.next() {
        let text = arg.to_string_lossy().into_owned();
        let (flag, inline) = match text.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => {
                (flag.to_string(), Some(value.to_string()))
            }
            _ => (text.clone(), None),
        };
        let mut value = |flag: &str| match &inline {
            Some(value) => Ok(value.clone()),
            None => args
                .next()
                .and_then(|v| v.into_string().ok())
                .ok_or_else(|| format!("{flag} needs a value")),
        };
        match flag.as_str() {
            "--launch" => set_once(&mut launch, value("--launch")?, "--launch")?,
            "--cold" if inline.is_none() => cold = true,
            "--create" if inline.is_none() => create = true,
            "--name" => set_once(&mut name, value("--name")?, "--name")?,
            "-h" | "--help" => return Ok(Command::EmulatorsHelp),
            _ => return Err(format!("frus emulators has no option `{text}`")),
        }
    }
    match (launch, create) {
        (Some(_), true) => Err("--launch and --create: one at a time".into()),
        (Some(id), false) => Ok(Command::Emulators(emulators::Action::Launch { id, cold })),
        (None, true) => Ok(Command::Emulators(emulators::Action::Create { name })),
        (None, false) if name.is_some() || cold => {
            Err("--name goes with --create, --cold with --launch".into())
        }
        (None, false) => Ok(Command::Emulators(emulators::Action::List)),
    }
}

fn parse_doctor(args: impl Iterator<Item = OsString>) -> Result<Command, String> {
    let mut options = doctor::Options::default();
    for arg in args {
        match arg.to_str() {
            Some("-v" | "--verbose") => options.verbose = true,
            Some("--fix") => options.fix = true,
            Some("--machine") => options.machine = true,
            Some("-h" | "--help") => return Ok(Command::DoctorHelp),
            _ => {
                return Err(format!(
                    "frus doctor has no option `{}`",
                    arg.to_string_lossy()
                ))
            }
        }
    }
    Ok(Command::Doctor(options))
}

fn parse_create(args: impl Iterator<Item = OsString>) -> Result<Command, String> {
    let mut args = args.peekable();
    let mut dir = None;
    let mut name = None;
    let mut org = None;
    let mut frus_path = None;
    let mut git = true;
    let mut fetch = true;
    let mut platforms = None;
    let mut deeplink = None;
    let mut description = None;
    let mut template = None;

    while let Some(arg) = args.next() {
        let Some(text) = arg.to_str() else {
            set_once(&mut dir, PathBuf::from(arg), "<directory>")?;
            continue;
        };
        // `--name=x` and `--name x` alike.
        let (flag, inline) = match text.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => (flag, Some(value.to_string())),
            _ => (text, None),
        };
        let mut value = |flag: &str| match &inline {
            Some(value) => Ok(value.clone()),
            None => args
                .next()
                .and_then(|value| value.into_string().ok())
                .ok_or_else(|| format!("{flag} needs a value")),
        };
        match flag {
            "-h" | "--help" => return Ok(Command::CreateHelp),
            "--name" => set_once(&mut name, value(flag)?, flag)?,
            "--org" => set_once(&mut org, value(flag)?, flag)?,
            "--frus-path" => set_once(&mut frus_path, PathBuf::from(value(flag)?), flag)?,
            "--no-git" if inline.is_none() => git = false,
            "--no-fetch" if inline.is_none() => fetch = false,
            "--platforms" => set_once(&mut platforms, platforms::parse_list(&value(flag)?)?, flag)?,
            "--deeplink" => set_once(
                &mut deeplink,
                platforms::Deeplink::parse(&value(flag)?)?,
                flag,
            )?,
            "--description" => set_once(&mut description, value(flag)?, flag)?,
            "--template" => set_once(&mut template, create::Template::parse(&value(flag)?)?, flag)?,
            _ if flag.starts_with('-') && flag != "-" => {
                return Err(format!("frus create has no option `{text}`"));
            }
            _ => set_once(&mut dir, PathBuf::from(text), "<directory>")?,
        }
    }

    let dir = dir.ok_or("frus create needs a directory: `frus create my_app`")?;
    Ok(Command::Create(Options {
        dir,
        name,
        org: org.unwrap_or_else(|| DEFAULT_ORG.to_string()),
        frus_path,
        git,
        fetch,
        platforms,
        deeplink,
        description,
        template: template.unwrap_or_default(),
    }))
}

fn parse_run(args: impl Iterator<Item = OsString>) -> Result<Command, String> {
    let args: Vec<OsString> = args.collect();
    let forwarded = forwarded_run_args(&args);
    let mut args = args.into_iter().peekable();
    let mut options = run::RunOptions {
        devices: Vec::new(),
        forwarded,
        mode: cargo::Mode::Debug,
        port: run::DEFAULT_PORT,
        args: Vec::new(),
        machine: false,
        hot: None,
        simulate: None,
        web: false,
        variant: variant::Variant::default(),
    };
    let mut port = None;
    let mut mode = None;
    while let Some(arg) = args.next() {
        let text = arg
            .into_string()
            .map_err(|arg| format!("`{}` is not valid text", arg.to_string_lossy()))?;
        if text == "--" {
            options.args.extend(
                args.by_ref()
                    .map(|rest| rest.to_string_lossy().into_owned()),
            );
            break;
        }
        let (flag, inline) = match text.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => {
                (flag.to_string(), Some(value.to_string()))
            }
            _ => (text.clone(), None),
        };
        let mut value = |flag: &str| match &inline {
            Some(value) => Ok(value.clone()),
            None => args
                .next()
                .and_then(|value| value.into_string().ok())
                .ok_or_else(|| format!("{flag} needs a value")),
        };
        // `--release`, `--profile`, `--flavor`, `--define`…: shared with `frus build`.
        if variant::parse_flag(
            &flag,
            inline.is_some(),
            &mut value,
            &mut options.variant,
            &mut mode,
        )? {
            continue;
        }
        match flag.as_str() {
            "-h" | "--help" => return Ok(Command::RunHelp),
            "-d" | "--device" => options.devices.push(value("--device")?),
            "--machine" if inline.is_none() => options.machine = true,
            "--hot" | "--no-hot" if inline.is_none() => {
                if options.hot.is_some() {
                    return Err("--hot and --no-hot: one of them, once".into());
                }
                options.hot = Some(flag == "--hot");
            }
            "--web" if inline.is_none() => options.web = true,
            "--port" => {
                let text = value(&flag)?;
                let number = text
                    .parse()
                    .map_err(|_| format!("--port takes a number, not `{text}`"))?;
                set_once(&mut port, number, "--port")?;
            }
            _ => return Err(format!("frus run has no option `{text}`")),
        }
    }
    if let Some(port) = port {
        options.port = port;
    }
    options.mode = mode.unwrap_or(cargo::Mode::Debug);
    Ok(Command::Run(options))
}

/// `frus run`'s arguments without the devices and `--machine`: what each device's own run is
/// started with when there are several (see `sessions`). Everything after `--` is the
/// application's, and kept as it is.
fn forwarded_run_args(args: &[OsString]) -> Vec<String> {
    let mut out = Vec::new();
    let mut args = args.iter().map(|a| a.to_string_lossy().into_owned());
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--" => {
                out.push(arg);
                out.extend(args.by_ref());
            }
            "-d" | "--device" => {
                args.next();
            }
            "--machine" => {}
            _ if arg.starts_with("--device=") => {}
            _ => out.push(arg),
        }
    }
    out
}

fn parse_build(args: impl Iterator<Item = OsString>) -> Result<Command, String> {
    let mut args = args.peekable();
    let mut target = None;
    let mut mode = None;
    let mut variant = variant::Variant::default();
    let mut split_per_abi = false;
    let mut format = None;
    let mut analyze = false;
    let mut compare = None;
    let mut font_subset = true;
    let mut page_text = true;
    while let Some(arg) = args.next() {
        let text = arg.to_string_lossy().into_owned();
        let (flag, inline) = match text.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => {
                (flag.to_string(), Some(value.to_string()))
            }
            _ => (text.clone(), None),
        };
        let mut value = |flag: &str| match &inline {
            Some(value) => Ok(value.clone()),
            None => args
                .next()
                .and_then(|value| value.into_string().ok())
                .ok_or_else(|| format!("{flag} needs a value")),
        };
        if variant::parse_flag(&flag, inline.is_some(), &mut value, &mut variant, &mut mode)? {
            continue;
        }
        match flag.as_str() {
            "-h" | "--help" => return Ok(Command::BuildHelp),
            "--split-per-abi" if inline.is_none() => split_per_abi = true,
            "--analyze-size" if inline.is_none() => analyze = true,
            "--no-font-subset" if inline.is_none() => font_subset = false,
            "--no-page-text" if inline.is_none() => page_text = false,
            "--compare" => set_once(
                &mut compare,
                PathBuf::from(value("--compare")?),
                "--compare",
            )?,
            "--format" => set_once(
                &mut format,
                installer::Format::parse(&value("--format")?)?,
                "--format",
            )?,
            flag if flag.starts_with('-') => {
                return Err(format!("frus build has no option `{text}`"));
            }
            word => set_once(&mut target, build::Target::parse(word)?, "the target")?,
        }
    }
    let target = target.ok_or(
        "frus build needs a target: `frus build apk`, `appbundle`, `web`, `desktop` or `installer`",
    )?;
    if analyze || compare.is_some() {
        if mode.is_some_and(|m| m != cargo::Mode::Release) {
            return Err(
                "--analyze-size measures the release build: leave out --debug and --profile".into(),
            );
        }
        if split_per_abi || format.is_some() || variant != variant::Variant::default() {
            return Err(
                "--analyze-size measures the plain release build: leave out --split-per-abi, \
                 --format, --flavor, --define and the version"
                    .into(),
            );
        }
        return Ok(Command::Size(size::Options {
            build: Some(target),
            file: None,
            compare,
        }));
    }
    Ok(Command::Build(build::Request {
        target,
        mode: mode.unwrap_or(cargo::Mode::Release),
        split_per_abi,
        format,
        variant,
        font_subset,
        page_text,
    }))
}

/// `frus fonts [--locale <tag>]…`.
fn parse_fonts(args: impl Iterator<Item = OsString>) -> Result<Command, String> {
    let mut locales = Vec::new();
    let mut args = args.peekable();
    while let Some(arg) = args.next() {
        let text = arg.to_string_lossy().into_owned();
        match text.split_once('=') {
            Some(("--locale", tag)) => locales.push(tag.to_string()),
            _ => match text.as_str() {
                "-h" | "--help" => return Ok(Command::FontsHelp),
                "--locale" => locales.push(
                    args.next()
                        .and_then(|a| a.into_string().ok())
                        .ok_or("--locale needs a language: --locale ar")?,
                ),
                other => return Err(format!("frus fonts has no option `{other}`")),
            },
        }
    }
    Ok(Command::Fonts { locales })
}

/// `frus size <apk|web|desktop|file> [--compare old.json]`.
fn parse_size(args: impl Iterator<Item = OsString>) -> Result<Command, String> {
    let mut what: Option<String> = None;
    let mut compare = None;
    let mut args = args.peekable();
    while let Some(arg) = args.next() {
        let text = arg.to_string_lossy().into_owned();
        match text.as_str() {
            "-h" | "--help" => return Ok(Command::SizeHelp),
            "--compare" => set_once(
                &mut compare,
                PathBuf::from(args.next().ok_or("--compare needs a file")?),
                "--compare",
            )?,
            flag if flag.starts_with('-') => {
                return Err(format!("frus size has no option `{flag}`"));
            }
            _ => set_once(&mut what, text, "what to measure")?,
        }
    }
    let what =
        what.ok_or("frus size needs a target or a file: `frus size apk`, `frus size app.wasm`")?;
    // A target's word, or a file.
    let looks_like_file = what.contains(['.', '/', '\\']);
    let (build, file) = match build::Target::parse(&what) {
        Ok(target) if !looks_like_file => (Some(target), None),
        _ => (None, Some(PathBuf::from(what))),
    };
    Ok(Command::Size(size::Options {
        build,
        file,
        compare,
    }))
}

/// A command's result, as the program's exit.
fn outcome(result: Result<ExitCode, String>) -> ExitCode {
    result.unwrap_or_else(|error| {
        eprintln!("error: {error}");
        ExitCode::FAILURE
    })
}

/// `frus env init`, `frus env check [flags]` (milestone 966).
fn parse_env(args: std::vec::IntoIter<OsString>) -> Result<Command, String> {
    let mut args = args;
    match args.next().as_ref().and_then(|a| a.to_str()) {
        None | Some("-h" | "--help") => Ok(Command::EnvHelp),
        Some("init") => match args.next() {
            None => Ok(Command::Env(env::Action::Init)),
            Some(other) => Err(format!(
                "frus env init takes no `{}`",
                other.to_string_lossy()
            )),
        },
        Some("check") => {
            let mut variant = variant::Variant::default();
            let mut mode = None;
            while let Some(arg) = args.next() {
                let text = arg.to_string_lossy().into_owned();
                if text == "-h" || text == "--help" {
                    return Ok(Command::EnvHelp);
                }
                let (flag, inline) = match text.split_once('=') {
                    Some((flag, value)) if flag.starts_with("--") => {
                        (flag.to_string(), Some(value.to_string()))
                    }
                    _ => (text.clone(), None),
                };
                let mut value = |flag: &str| match &inline {
                    Some(value) => Ok(value.clone()),
                    None => args
                        .next()
                        .and_then(|value| value.into_string().ok())
                        .ok_or_else(|| format!("{flag} needs a value")),
                };
                let known = variant::parse_flag(
                    &flag,
                    inline.is_some(),
                    &mut value,
                    &mut variant,
                    &mut mode,
                )?;
                if !known
                    || mode.is_some()
                    || variant.build_name.is_some()
                    || variant.build_number.is_some()
                {
                    return Err(format!(
                        "frus env check takes --flavor, --define and --define-from-file, not \
                         `{flag}`"
                    ));
                }
            }
            Ok(Command::Env(env::Action::Check(variant)))
        }
        Some(sub @ ("encrypt" | "decrypt")) => {
            let sub = sub.to_string();
            let mut parsed = env::CryptoArgs::default();
            while let Some(arg) = args.next() {
                let text = arg.to_string_lossy().into_owned();
                let (flag, inline) = match text.split_once('=') {
                    Some((flag, value)) if flag.starts_with("--") => {
                        (flag.to_string(), Some(value.to_string()))
                    }
                    _ => (text.clone(), None),
                };
                let mut value = |flag: &str| match &inline {
                    Some(value) => Ok(value.clone()),
                    None => args
                        .next()
                        .and_then(|value| value.into_string().ok())
                        .ok_or_else(|| format!("{flag} needs a value")),
                };
                match flag.as_str() {
                    "-h" | "--help" => return Ok(Command::EnvHelp),
                    "-p" | "--password" => {
                        let password = value("--password")?;
                        set_once(&mut parsed.password, password, "--password")?;
                    }
                    "-o" | "--output" => {
                        let output = PathBuf::from(value("--output")?);
                        set_once(&mut parsed.output, output, "--output")?;
                    }
                    "--force" if sub == "decrypt" && inline.is_none() => parsed.force = true,
                    other if other.starts_with('-') && other.len() > 1 => {
                        return Err(format!(
                            "frus env {sub} takes files, --password and --output{}, not `{other}`",
                            if sub == "decrypt" { " and --force" } else { "" }
                        ))
                    }
                    _ => parsed.files.push(PathBuf::from(arg)),
                }
            }
            if parsed.output.is_some() && parsed.files.len() != 1 {
                return Err(format!(
                    "--output names the output of one file: give frus env {sub} that one file"
                ));
            }
            Ok(Command::Env(if sub == "encrypt" {
                env::Action::Encrypt(parsed)
            } else {
                env::Action::Decrypt(parsed)
            }))
        }
        Some("build") => {
            let mut output_dir = None;
            let mut options = crate::env_package::BuildOptions::default();
            while let Some(arg) = args.next() {
                let text = arg.to_string_lossy().into_owned();
                let (flag, inline) = match text.split_once('=') {
                    Some((flag, value)) if flag.starts_with("--") => {
                        (flag.to_string(), Some(value.to_string()))
                    }
                    _ => (text.clone(), None),
                };
                match flag.as_str() {
                    "-h" | "--help" => return Ok(Command::EnvHelp),
                    "--output-dir" => {
                        let name = match inline {
                            Some(value) => value,
                            None => args
                                .next()
                                .and_then(|value| value.into_string().ok())
                                .ok_or_else(|| "--output-dir needs a value".to_string())?,
                        };
                        set_once(&mut output_dir, name, "--output-dir")?;
                    }
                    "--all-flavors" | "--one-flavor" if inline.is_none() => {
                        let wanted = if flag == "--all-flavors" {
                            crate::env_package::Flavors::All
                        } else {
                            crate::env_package::Flavors::One
                        };
                        if options.flavors.is_some_and(|given| given != wanted) {
                            return Err("--all-flavors and --one-flavor: one of them".to_string());
                        }
                        options.flavors = Some(wanted);
                    }
                    "--env-file" | "-e" => {
                        let files = match inline {
                            Some(value) => value,
                            None => args
                                .next()
                                .and_then(|value| value.into_string().ok())
                                .ok_or_else(|| format!("{flag} needs a file"))?,
                        };
                        // `--env-file .env.dev,.env.prod` or the flag again.
                        options.env_files.extend(
                            files
                                .split(',')
                                .map(str::trim)
                                .filter(|f| !f.is_empty())
                                .map(str::to_string),
                        );
                    }
                    "--no-encrypt" if inline.is_none() => options.no_encrypt = true,
                    other => {
                        return Err(format!(
                            "frus env build takes --output-dir, --all-flavors, --one-flavor, \
                             --env-file and --no-encrypt, not `{other}`"
                        ))
                    }
                }
            }
            options.name = output_dir.unwrap_or_else(|| env::PACKAGE.to_string());
            env::check_package_name(&options.name)?;
            Ok(Command::Env(env::Action::Build(options)))
        }
        Some(other) => Err(format!(
            "frus env takes `init`, `check`, `build`, `encrypt` or `decrypt`, not `{other}`"
        )),
    }
}

fn plural(count: usize, word: &str) -> String {
    match count {
        1 => format!("1 {word}"),
        n => format!("{n} {word}s"),
    }
}

pub(crate) fn set_once<T>(slot: &mut Option<T>, value: T, what: &str) -> Result<(), String> {
    if slot.is_some() {
        return Err(format!("{what} is given twice"));
    }
    *slot = Some(value);
    Ok(())
}

/// What `frus create` prints once the application is written: where it is, and the commands
/// that run it.
fn report(created: &Created) -> String {
    let project = &created.project;
    let dir = created.dir.display();
    if created.existing {
        return report_existing(created);
    }
    // A package or a plugin: a library, with no platform of its own (milestone 791).
    if created.platforms.is_empty() {
        let cd = if created.dir == std::path::Path::new(".") {
            String::new()
        } else {
            format!("  cd {}\n", quote(&dir.to_string()))
        };
        let example = if created.written.iter().any(|f| f.ends_with("gallery.rs")) {
            "gallery"
        } else {
            "demo"
        };
        return format!(
            "Created {} in {dir} ({} files).\n\nTo try it:\n\n{cd}  frus test\n  \
             cargo run --example {example}\n\nREADME.md says how an application uses it.\n",
            project.project_name,
            created.written.len()
        );
    }
    let mut out = format!(
        "Created {} in {dir} ({} files).\n",
        project.project_name,
        created.written.len()
    );
    if created.kept > 0 {
        out.push_str(&format!(
            "{} of the template's files were there already and are left as they are.\n",
            created.kept
        ));
    }
    match &created.git {
        Git::Initialised => out.push_str("Initialised a git repository.\n"),
        Git::InsideRepository => {
            out.push_str("The directory is inside a git repository already: no new one.\n");
        }
        Git::Failed(why) => out.push_str(&format!("No git repository: {why}\n")),
        Git::Skipped => {}
    }
    use platforms::AppPlatform;
    let made_for = &created.platforms;
    if made_for.as_slice() != AppPlatform::ALL {
        out.push_str(&format!(
            "Made for {}. `frus create --platforms <list> .` adds others later.\n",
            platforms::words(made_for)
        ));
    }
    let cd = if created.dir == std::path::Path::new(".") {
        String::new()
    } else {
        format!("  cd {}\n", quote(&dir.to_string()))
    };
    out.push_str(&format!("\nTo run it:\n\n{cd}"));
    let has = |platform| made_for.contains(&platform);
    if made_for.contains(&AppPlatform::host()) {
        out.push_str("  frus run                   # on this computer\n");
    }
    if has(AppPlatform::Android) {
        out.push_str("  frus run -d android        # on the connected phone\n");
    }
    if has(AppPlatform::Web) {
        out.push_str("  frus run -d web            # in a browser\n");
    }
    if made_for.contains(&AppPlatform::host()) && has(AppPlatform::Android) {
        out.push_str("  frus run -d all            # on this computer and the phone at once\n");
    }
    out.push_str(
        "\nWhat a platform needs and this machine lacks is installed on the way.\n\
         Shipping and the releases are in README.md.\n",
    );
    if has(AppPlatform::Android) {
        out.push_str(&format!(
            "The Android package is {}: settle it before the first release.\n",
            project.android_package()
        ));
    }
    if let Some(link) = &created.deeplink {
        out.push_str(&deeplink_report(
            link,
            &project.android_package(),
            has(AppPlatform::Android),
        ));
    }
    out
}

/// What `frus create --deeplink` says: how to try a link, and what the host must serve.
fn deeplink_report(link: &platforms::Deeplink, package: &str, android: bool) -> String {
    let example = link.example();
    let mut out = format!(
        "\n{example} opens the application at the location /home: a router's page, or \
         Application::open_location.\n"
    );
    if android {
        out.push_str(&format!(
            "Try it on the phone: adb shell am start -a android.intent.action.VIEW -d \"{example}\"\n"
        ));
    }
    if let Some(json) = link.assetlinks(package).filter(|_| android) {
        out.push_str(&format!(
            "\nAndroid opens these links without asking once {}/.well-known/assetlinks.json \
             says so:\n\n{json}\nThe fingerprint is your release key's: \
             keytool -list -v -keystore release.keystore\n",
            link.text()
        ));
    }
    if let Some(scheme) = link.scheme() {
        out.push_str(&format!(
            "On a Mac the .app frus builds declares {scheme}://; Windows and Linux learn it when \
             the application is installed (a registry key, a .desktop file).\n"
        ));
    }
    out
}

/// What `frus create` prints in an application that was there: what came back.
fn report_existing(created: &Created) -> String {
    let name = &created.project.project_name;
    if created.written.is_empty() && created.manifest_changes.is_empty() {
        return format!(
            "{name} has every file the template gives an application: nothing to recreate.\n"
        );
    }
    let mut out = String::new();
    if !created.written.is_empty() {
        // A platform added writes files that were never there; otherwise they came back.
        let verb = if created.manifest_changes.is_empty() {
            "Recreated"
        } else {
            "Wrote"
        };
        out.push_str(&format!(
            "{verb} {} missing file{} in {name}:\n",
            created.written.len(),
            if created.written.len() == 1 { "" } else { "s" }
        ));
        for path in &created.written {
            out.push_str(&format!("  {path}\n"));
        }
    }
    if !created.manifest_changes.is_empty() {
        out.push_str("Added:\n");
        for change in &created.manifest_changes {
            out.push_str(&format!("  {change}\n"));
        }
    }
    out.push_str(if created.manifest_changes.is_empty() {
        "Nothing that was there has been changed.\n"
    } else {
        "Nothing else that was there has been changed.\n"
    });
    if let Some(link) = &created.deeplink {
        out.push_str(&deeplink_report(
            link,
            &created.project.android_package(),
            created.platforms.contains(&platforms::AppPlatform::Android),
        ));
    }
    out
}

/// A path as a shell needs it typed.
fn quote(path: &str) -> String {
    if path.contains(|c: char| c.is_whitespace() || "'\"$&;()|<>".contains(c)) {
        format!("\"{path}\"")
    } else {
        path.to_string()
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::template::FILES;

    fn args(line: &str) -> Vec<OsString> {
        line.split_whitespace().map(OsString::from).collect()
    }

    fn create_options(line: &str) -> Options {
        match parse(args(line)) {
            Ok(Command::Create(options)) => options,
            other => panic!("{line}: {other:?}"),
        }
    }

    #[test]
    fn bare_frus_opens_the_workbench_only_in_a_terminal() {
        assert!(opens_workbench(true, true, Some("xterm-256color")));
        assert!(opens_workbench(true, true, None));
        // Piped, scripted, or a terminal without a cursor: the usage.
        assert!(!opens_workbench(true, false, Some("xterm-256color")));
        assert!(!opens_workbench(true, true, Some("dumb")));
        // Built without it.
        assert!(!opens_workbench(false, true, None));
    }

    #[test]
    fn commands() {
        assert_eq!(parse(args("")), Ok(Command::Help));
        assert_eq!(parse(args("help")), Ok(Command::Help));
        assert_eq!(parse(args("--help")), Ok(Command::Help));
        assert_eq!(parse(args("help create")), Ok(Command::CreateHelp));
        assert_eq!(parse(args("create --help")), Ok(Command::CreateHelp));
        assert_eq!(parse(args("create app -h")), Ok(Command::CreateHelp));
        assert_eq!(parse(args("--version")), Ok(Command::Version));
        assert_eq!(parse(args("-V")), Ok(Command::Version));
        assert!(parse(args("deploy"))
            .unwrap_err()
            .contains("no command `deploy`"));
        assert!(parse(args("help deploy"))
            .unwrap_err()
            .contains("no command `deploy`"));
        assert_eq!(parse(args("help run")), Ok(Command::RunHelp));
        assert_eq!(parse(args("build -h")), Ok(Command::BuildHelp));
        assert_eq!(parse(args("devices")), Ok(Command::Devices));
        assert_eq!(parse(args("devices --help")), Ok(Command::DevicesHelp));
    }

    fn run_options(line: &str) -> run::RunOptions {
        match parse(args(line)) {
            Ok(Command::Run(options)) => options,
            other => panic!("{line}: {other:?}"),
        }
    }

    #[test]
    fn run_options_parse() {
        let plain = run_options("run");
        assert!(plain.devices.is_empty());
        assert_eq!(plain.mode, cargo::Mode::Debug);
        assert_eq!(plain.port, run::DEFAULT_PORT);
        assert!(!plain.web);
        assert_eq!(plain.hot, None, "decided by run once the device is known");
        assert_eq!(run_options("run --hot").hot, Some(true));
        assert_eq!(run_options("run --no-hot").hot, Some(false));

        let web = run_options("run -d iphone-15 --web");
        assert_eq!(web.devices, ["iphone-15"]);
        assert!(web.web);
        assert_eq!(web.simulate, None, "set by run once the device is known");

        let full = run_options("run -d edge --release --port=9000 -- /widget/button --flag");
        assert_eq!(full.devices, ["edge"]);
        assert_eq!(full.mode, cargo::Mode::Release);
        assert_eq!(full.port, 9000);
        assert_eq!(full.args, ["/widget/button", "--flag"]);
        assert!(!full.machine);
        assert!(run_options("run --machine -d windows").machine);
        assert_eq!(parse(args("daemon")), Ok(Command::Daemon));

        assert_eq!(run_options("run --device=android").devices, ["android"]);
        let error = |line| parse(args(line)).unwrap_err();
        assert!(error("run -d").contains("needs a value"));
        assert!(error("run --port x").contains("takes a number"));
        assert!(error("run --verbose").contains("no option `--verbose`"));
        assert!(error("run --hot --no-hot").contains("one of them"));
        assert!(error("run --no-hot --no-hot").contains("one of them"));
        assert!(error("run --hot=yes").contains("no option"));

        let profile = run_options("run --profile --flavor dev --define=API_URL=http://x:1/");
        assert_eq!(profile.mode, cargo::Mode::Profile);
        assert_eq!(profile.variant.flavor.as_deref(), Some("dev"));
        assert_eq!(
            profile.variant.defines,
            [variant::Define::Value(
                "API_URL".into(),
                "http://x:1/".into()
            )]
        );
        assert!(error("run --release --profile").contains("one mode at a time"));
        let numbered = run_options("run --build-name 2.0.0 --build-number 3");
        assert_eq!(numbered.variant.build_name.as_deref(), Some("2.0.0"));
    }

    fn build_request(line: &str) -> build::Request {
        match parse(args(line)) {
            Ok(Command::Build(request)) => request,
            other => panic!("{line}: {other:?}"),
        }
    }

    /// `-d` as often as there are devices, or `all`; each device's own run gets the rest of the
    /// command line (milestone 791).
    #[test]
    fn several_devices_are_read() {
        let several = run_options("run -d windows --release -d android --port 9000 -- /home -d x");
        assert_eq!(several.devices, ["windows", "android"]);
        assert_eq!(several.args, ["/home", "-d", "x"]);
        assert_eq!(
            several.forwarded,
            ["--release", "--port", "9000", "--", "/home", "-d", "x"]
        );
        let all = run_options("run -d all --machine --device=edge --no-hot");
        assert_eq!(all.devices, ["all", "edge"]);
        assert!(all.machine);
        assert_eq!(all.forwarded, ["--no-hot"]);
        // The variant reaches every device's run (milestone 790).
        let flavored =
            run_options("run -d all --flavor dev --define API_URL=x --build-number 4 --profile");
        assert_eq!(flavored.variant.flavor.as_deref(), Some("dev"));
        assert_eq!(flavored.mode, cargo::Mode::Profile);
        assert_eq!(
            flavored.forwarded,
            [
                "--flavor",
                "dev",
                "--define",
                "API_URL=x",
                "--build-number",
                "4",
                "--profile"
            ]
        );
    }

    #[test]
    fn build_options_parse() {
        let apk = build_request("build apk");
        assert_eq!(apk.target, build::Target::Apk);
        assert_eq!(apk.mode, cargo::Mode::Release);
        assert!(!apk.split_per_abi);
        assert_eq!(apk.variant, variant::Variant::default());
        assert_eq!(build_request("build --debug web").mode, cargo::Mode::Debug);
        assert_eq!(
            build_request("build web --profile").mode,
            cargo::Mode::Profile
        );
        let split = build_request("build apk --split-per-abi --flavor=prod --build-number 9");
        assert!(split.split_per_abi);
        assert_eq!(split.variant.flavor.as_deref(), Some("prod"));
        assert_eq!(split.variant.build_number, Some(9));
        let bundle = build_request("build appbundle --define A=1 --define-from-file x.env");
        assert_eq!(bundle.target, build::Target::AppBundle);
        assert_eq!(bundle.variant.defines.len(), 2);
        let error = |line| parse(args(line)).unwrap_err();
        assert!(error("build").contains("needs a target"));
        assert!(error("build apk web").contains("given twice"));
        assert!(error("build ios").contains("not `ios`"));
        assert!(error("build apk --debug --profile").contains("one mode at a time"));
        assert!(error("build apk --split-per-abi=yes").contains("no option"));
        assert!(error("build apk --flavor").contains("needs a value"));
        assert_eq!(apk.format, None);
        assert_eq!(
            build_request("build installer --format msix").format,
            Some(installer::Format::Msix)
        );
        assert_eq!(
            build_request("build installer --format=appimage").format,
            Some(installer::Format::AppImage)
        );
        assert!(error("build installer --format zip").contains("not `zip`"));
        assert!(error("build installer --format deb --format rpm").contains("given twice"));
        // The page's text is written unless asked not to (milestones 830, 833).
        assert!(build_request("build web").page_text);
        assert!(!build_request("build web --no-page-text").page_text);
        assert!(!build_request("build --no-page-text --debug web").page_text);
        assert!(error("build web --no-page-text=yes").contains("no option"));
    }

    #[test]
    fn size_options_parse() {
        let measure = |line| match parse(args(line)) {
            Ok(Command::Size(options)) => options,
            other => panic!("{line}: {other:?}"),
        };
        assert_eq!(
            measure("build apk --analyze-size"),
            size::Options {
                build: Some(build::Target::Apk),
                file: None,
                compare: None,
            }
        );
        let compared = measure("build --analyze-size web --compare old.json");
        assert_eq!(compared.build, Some(build::Target::Web));
        assert_eq!(compared.compare, Some(PathBuf::from("old.json")));
        assert_eq!(measure("size desktop").build, Some(build::Target::Desktop));
        let file = measure("size target/x/app.wasm --compare a.json");
        assert_eq!(file.build, None);
        assert_eq!(file.file, Some(PathBuf::from("target/x/app.wasm")));
        assert_eq!(parse(args("size --help")), Ok(Command::SizeHelp));
        assert_eq!(parse(args("help size")), Ok(Command::SizeHelp));
        let error = |line| parse(args(line)).unwrap_err();
        assert!(error("size").contains("needs a target or a file"));
        assert!(error("build apk --analyze-size --debug").contains("release"));
        assert!(error("size apk --what").contains("no option"));
    }

    #[test]
    fn emulators_and_clean_are_read() {
        use emulators::Action;
        assert_eq!(
            parse(args("emulators")),
            Ok(Command::Emulators(Action::List))
        );
        assert_eq!(
            parse(args("emulators --launch pixel_7 --cold")),
            Ok(Command::Emulators(Action::Launch {
                id: "pixel_7".into(),
                cold: true
            }))
        );
        assert_eq!(
            parse(args("emulators --create --name=mine")),
            Ok(Command::Emulators(Action::Create {
                name: Some("mine".into())
            }))
        );
        assert!(parse(args("emulators --launch a --create")).is_err());
        assert!(parse(args("emulators --name x")).is_err());
        assert_eq!(parse(args("emulators --help")), Ok(Command::EmulatorsHelp));
        assert_eq!(parse(args("help emulators")), Ok(Command::EmulatorsHelp));
        assert_eq!(parse(args("clean")), Ok(Command::Clean));
        assert_eq!(parse(args("clean --shared")), Ok(Command::CleanShared));
        assert_eq!(
            parse(args("precache")),
            Ok(Command::Precache(warm::For::Desktop))
        );
        assert_eq!(
            parse(args("precache web")),
            Ok(Command::Precache(warm::For::Web))
        );
        assert!(parse(args("precache ios")).is_err());
        assert!(!create_options("create app --no-fetch").fetch);
        assert_eq!(
            parse(args("plugins")),
            Ok(Command::Plugins(plugins::Platform::Android))
        );
        assert_eq!(
            parse(args("plugins ios")),
            Ok(Command::Plugins(plugins::Platform::Ios))
        );
        assert_eq!(parse(args("help plugins")), Ok(Command::PluginsHelp));
        assert_eq!(parse(args("help env")), Ok(Command::EnvHelp));
        assert_eq!(parse(args("env")), Ok(Command::EnvHelp));
        assert_eq!(parse(args("env init")), Ok(Command::Env(env::Action::Init)));
        assert_eq!(
            parse(args(
                "env check --flavor prod --define-from-file=ci.env --define A=1"
            )),
            Ok(Command::Env(env::Action::Check(variant::Variant {
                flavor: Some("prod".into()),
                defines: vec![
                    variant::Define::File("ci.env".into()),
                    variant::Define::Value("A".into(), "1".into()),
                ],
                ..variant::Variant::default()
            })))
        );
        assert!(parse(args("env check --release"))
            .unwrap_err()
            .contains("not `--release`"));
        assert!(parse(args("env check --build-number 3"))
            .unwrap_err()
            .contains("not `--build-number`"));
        assert!(parse(args("env init x")).unwrap_err().contains("no `x`"));
        assert!(parse(args("env print"))
            .unwrap_err()
            .contains("`init`, `check`, `build`, `encrypt` or `decrypt`"));
        // Milestones 1011 and 1012.
        use crate::env_package::{BuildOptions, Flavors};
        assert_eq!(
            parse(args("env build")),
            Ok(Command::Env(env::Action::Build(BuildOptions::default())))
        );
        assert_eq!(
            parse(args("env build --output-dir=app-env")),
            Ok(Command::Env(env::Action::Build(BuildOptions {
                name: "app-env".into(),
                ..BuildOptions::default()
            })))
        );
        // Milestone 1013.
        assert_eq!(
            parse(args(
                "env build --all-flavors --env-file .env.dev,.env.prod -e .env.stg --no-encrypt"
            )),
            Ok(Command::Env(env::Action::Build(BuildOptions {
                flavors: Some(Flavors::All),
                env_files: vec![".env.dev".into(), ".env.prod".into(), ".env.stg".into()],
                no_encrypt: true,
                ..BuildOptions::default()
            })))
        );
        assert_eq!(
            parse(args("env build --one-flavor")),
            Ok(Command::Env(env::Action::Build(BuildOptions {
                flavors: Some(Flavors::One),
                ..BuildOptions::default()
            })))
        );
        assert!(parse(args("env build --all-flavors --one-flavor"))
            .unwrap_err()
            .contains("one of them"));
        assert!(parse(args("env build --env-file"))
            .unwrap_err()
            .contains("needs a file"));
        assert!(parse(args("env build --output-dir type"))
            .unwrap_err()
            .contains("taken"));
        assert!(parse(args("env build --output-dir a --output-dir b"))
            .unwrap_err()
            .contains("--output-dir"));
        assert!(parse(args("env build x")).unwrap_err().contains("not `x`"));
        assert_eq!(
            parse(args("env encrypt")),
            Ok(Command::Env(env::Action::Encrypt(
                env::CryptoArgs::default()
            )))
        );
        assert_eq!(
            parse(args(
                "env encrypt .env.prod --password=s3cret-pass -o prod.enc"
            )),
            Ok(Command::Env(env::Action::Encrypt(env::CryptoArgs {
                files: vec![".env.prod".into()],
                password: Some("s3cret-pass".into()),
                output: Some("prod.enc".into()),
                force: false,
            })))
        );
        assert_eq!(
            parse(args(
                "env decrypt --force -p s3cret-pass .env.encrypted .env.dev.encrypted"
            )),
            Ok(Command::Env(env::Action::Decrypt(env::CryptoArgs {
                files: vec![".env.encrypted".into(), ".env.dev.encrypted".into()],
                password: Some("s3cret-pass".into()),
                output: None,
                force: true,
            })))
        );
        assert!(parse(args("env encrypt --force"))
            .unwrap_err()
            .contains("not `--force`"));
        assert!(parse(args("env decrypt --output x"))
            .unwrap_err()
            .contains("one file"));
        assert!(parse(args("env encrypt a b -o x"))
            .unwrap_err()
            .contains("one file"));
        assert!(parse(args("env encrypt --password"))
            .unwrap_err()
            .contains("needs a value"));
        assert_eq!(parse(args("env decrypt --help")), Ok(Command::EnvHelp));
        assert_eq!(
            parse(args("plugins stubs")),
            Ok(Command::PluginStubs { check: false })
        );
        assert_eq!(
            parse(args("plugins stubs --check")),
            Ok(Command::PluginStubs { check: true })
        );
        assert!(parse(args("plugins stubs --write")).is_err());
        assert!(parse(args("plugins ipados")).is_err());
        assert_eq!(
            parse(args("test")),
            Ok(Command::Test {
                filter: None,
                verbose: false,
                variant: variant::Variant::default(),
            })
        );
        assert_eq!(
            parse(args("test adds -v")),
            Ok(Command::Test {
                filter: Some("adds".into()),
                verbose: true,
                variant: variant::Variant::default(),
            })
        );
        assert_eq!(
            parse(args("test --flavor dev --define=A=1 adds")),
            Ok(Command::Test {
                filter: Some("adds".into()),
                verbose: false,
                variant: variant::Variant {
                    flavor: Some("dev".into()),
                    defines: vec![variant::Define::Value("A".into(), "1".into())],
                    ..variant::Variant::default()
                },
            })
        );
        assert!(parse(args("test --what")).is_err());
        assert!(parse(args("test --release")).is_err());
        assert!(parse(args("test --flavor")).is_err());
        assert_eq!(parse(args("analyze")), Ok(Command::Analyze { fix: false }));
        assert_eq!(
            parse(args("analyze --fix")),
            Ok(Command::Analyze { fix: true })
        );
        assert!(parse(args("analyze --all")).is_err());
        assert!(parse(args("clean --all")).is_err());
    }

    #[test]
    fn create_defaults() {
        let options = create_options("create my_app");
        assert_eq!(
            options,
            Options {
                dir: PathBuf::from("my_app"),
                name: None,
                org: "com.example".into(),
                frus_path: None,
                git: true,
                fetch: true,
                platforms: None,
                deeplink: None,
                description: None,
                template: create::Template::App,
            }
        );
    }

    #[test]
    fn create_options_in_both_spellings_and_any_order() {
        let options = create_options(
            "create --org com.acme apps/x --name=my-app --frus-path=../frus --no-git",
        );
        assert_eq!(options.dir, PathBuf::from("apps/x"));
        assert_eq!(options.name.as_deref(), Some("my-app"));
        assert_eq!(options.org, "com.acme");
        assert_eq!(options.frus_path, Some(PathBuf::from("../frus")));
        assert!(!options.git);
    }

    #[test]
    fn create_mistakes() {
        let error = |line| parse(args(line)).unwrap_err();
        assert!(error("create").contains("needs a directory"));
        assert!(error("create a b").contains("<directory> is given twice"));
        assert!(error("create a --name").contains("--name needs a value"));
        assert!(error("create a --org x --org y").contains("--org is given twice"));
        assert!(error("create a --force").contains("no option `--force`"));
        assert!(error("create a --no-git=yes").contains("no option `--no-git=yes`"));
    }

    #[test]
    fn the_report_says_how_to_run_it() {
        let created = Created {
            project: create::Project::new("my_app", "com.acme").unwrap(),
            dir: PathBuf::from("my apps/my_app"),
            written: vec!["Cargo.toml".to_string(); 14],
            kept: 0,
            existing: false,
            git: Git::Initialised,
            platforms: platforms::AppPlatform::ALL.to_vec(),
            deeplink: None,
            manifest_changes: Vec::new(),
        };
        let out = report(&created);
        assert!(
            out.starts_with("Created my_app in my apps/my_app (14 files).\n"),
            "{out}"
        );
        assert!(out.contains("Initialised a git repository."));
        assert!(
            out.contains("  cd \"my apps/my_app\"\n  frus run "),
            "{out}"
        );
        assert!(out.contains("com.acme.my_app"));

        let here = Created {
            dir: PathBuf::from("."),
            git: Git::Skipped,
            ..created
        };
        let out = report(&here);
        assert!(!out.contains("cd "), "{out}");
        assert!(!out.contains("git"), "{out}");

        let restored = Created {
            written: vec!["web/index.html".to_string()],
            kept: 13,
            existing: true,
            ..here.clone()
        };
        assert_eq!(
            report(&restored),
            "Recreated 1 missing file in my_app:\n  web/index.html\n\
             Nothing that was there has been changed.\n"
        );
        let whole = Created {
            written: Vec::new(),
            ..restored.clone()
        };
        assert!(report(&whole).contains("nothing to recreate"));

        // A platform added (milestone 791): its files, and what the manifest gained.
        let added = Created {
            manifest_changes: vec!["Cargo.toml: the web section".into()],
            ..restored
        };
        assert_eq!(
            report(&added),
            "Wrote 1 missing file in my_app:\n  web/index.html\n\
             Added:\n  Cargo.toml: the web section\n\
             Nothing else that was there has been changed.\n"
        );
    }

    // --- The template and the crate stay in step ---

    fn template_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("template")
    }

    fn template_text(path: &str) -> String {
        let file = FILES.iter().find(|file| file.path == path).unwrap();
        std::str::from_utf8(file.bytes)
            .unwrap()
            .replace("\r\n", "\n")
    }

    /// Every file in `template/` is built into the program, and nothing else is.
    #[test]
    fn every_template_file_is_built_in() {
        fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(root, &path, out);
                } else {
                    let relative = path.strip_prefix(root).unwrap();
                    let parts: Vec<_> = relative
                        .components()
                        .map(|c| c.as_os_str().to_str().unwrap())
                        .collect();
                    out.push(parts.join("/"));
                }
            }
        }
        let mut on_disk = Vec::new();
        walk(&template_dir(), &template_dir(), &mut on_disk);
        on_disk.sort();
        let built_in: Vec<String> = FILES.iter().map(|file| file.path.to_string()).collect();
        assert_eq!(built_in, on_disk, "template.rs's list and template/ differ");
    }

    /// The package's and the plugin's templates are built in whole too (milestone 791).
    #[test]
    fn every_library_template_file_is_built_in() {
        fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(root, &path, out);
                } else {
                    let relative = path.strip_prefix(root).unwrap();
                    let parts: Vec<_> = relative
                        .components()
                        .map(|c| c.as_os_str().to_str().unwrap())
                        .collect();
                    out.push(parts.join("/"));
                }
            }
        }
        for (dir, files) in [
            ("template-package", crate::template::PACKAGE_FILES),
            ("template-plugin", crate::template::PLUGIN_FILES),
        ] {
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(dir);
            let mut on_disk = Vec::new();
            walk(&root, &root, &mut on_disk);
            on_disk.sort();
            let built_in: Vec<String> = files.iter().map(|f| f.path.to_string()).collect();
            assert_eq!(built_in, on_disk, "{dir}");
        }
    }

    #[test]
    fn the_template_is_read() {
        assert_eq!(create_options("create a").template, create::Template::App);
        assert_eq!(
            create_options("create a --template package").template,
            create::Template::Package
        );
        assert_eq!(
            create_options("create a --template=plugin").template,
            create::Template::Plugin
        );
        assert!(parse(args("create a --template game"))
            .unwrap_err()
            .contains("app, package or plugin"));
    }

    /// The files `frus create` copies untouched are the ones `cargo generate` is told to.
    #[test]
    fn the_verbatim_files_are_the_cargo_generate_excludes() {
        let config = template_text("cargo-generate.toml");
        let exclude = config
            .lines()
            .find(|line| line.starts_with("exclude = "))
            .unwrap();
        assert_eq!(exclude, r#"exclude = ["*.png", ".github/workflows/*.yml"]"#);
        let verbatim: Vec<_> = FILES
            .iter()
            .map(|f| f.path)
            .filter(|path| create::is_verbatim(path))
            .collect();
        assert_eq!(verbatim.len(), 7, "{verbatim:?}");
    }

    /// A new application depends on the frus this tool was released with, and asks for the
    /// compiler frus asks for.
    #[test]
    fn the_template_tracks_this_release() {
        let manifest = template_text("Cargo.toml.liquid");
        let version = env!("CARGO_PKG_VERSION");
        let major_minor: Vec<_> = version.split('.').take(2).collect();
        let requirement = format!("frus = \"{}\"", major_minor.join("."));
        assert!(
            manifest.lines().any(|line| line == requirement),
            "the template should depend on {requirement}"
        );
        let rust_version = format!("rust-version = \"{}\"", env!("CARGO_PKG_RUST_VERSION"));
        assert!(
            manifest.lines().any(|line| line == rust_version),
            "the template should ask for {rust_version}"
        );
    }
}
