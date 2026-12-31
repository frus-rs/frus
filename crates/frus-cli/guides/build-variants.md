# Build modes, flavors and releases

One application, built several ways: in debug while you work, in profile to measure it, in
release to ship it; as a `dev`, `staging` or `prod` flavor; with values the code reads at build
time; with the version a store expects. `frus run` and `frus build` take the same flags for all
of it, and the code reads the result with a few functions of `frus`.

## Modes

| flag | what it is | hot reload | frames timed |
| --- | --- | --- | --- |
| `--debug` (the default of `frus run`) | checks on, quick to build | yes | when asked |
| `--profile` | optimised as a release is, symbols kept | no | yes, in the log |
| `--release` (the default of `frus build`) | what ships | no | when asked |

```sh
frus run --profile               # measure: the frame timings appear in the log every 2 s
frus run -d android --profile
frus build apk --profile         # a package to try on a device, signed with the debug key
```

A profile build uses cargo's `profile` profile, which `frus create` writes into `Cargo.toml`:

```toml
[profile.profile]
inherits = "release"
strip = false
debug = "line-tables-only"
```

A project made before it existed builds in profile all the same: `frus` gives cargo that
profile through its environment. Its frame timings are the ones `FRUS_FRAME_STATS=1` turns on
in any build (`FRUS_FRAME_STATS=0` turns them off). Each line ends with the GPU memory the
renderer holds — its textures and what they take — so a page that leaves memory behind it
shows from one line to the next.

The code knows its mode:

```rust
if frus::build_mode() == frus::BuildMode::Debug {
    frus::log::debug!("a development build");
}
```

## Values for the code

```sh
frus run --define API_URL=http://localhost:3000 --define RETRIES=3
frus build web --define-from-file config/prod.json
frus build apk --define-from-file .env.production
```

`frus::define!` reads one. It is a constant of the build: nothing is read at run time, and a
build given another value compiles again by itself, for every platform.

```rust
// `Option<&'static str>`: None when the build was not given it.
let analytics = frus::define!("ANALYTICS_KEY");

// With a default, a `&'static str` that can be a constant.
const API_URL: &str = frus::define!("API_URL", "https://example.com");
# let _ = (analytics, API_URL);
```

A file is a JSON object (`{"API_URL": "https://…", "RETRIES": 3}`) or a `.env` file
(`API_URL=https://…`, read as the next section says). A key is letters, digits and `_`.

A define is compiled into the program: never put a secret there that the person running the
program must not read.

### The project's `.env` files

Beside `Cargo.toml`, a `.env` file gives every build its values, and `.env.<flavor>` those of
one flavor, with no flag: `frus run --flavor dev` reads `.env`, then `.env.dev`. The two flavors
almost every application has take either name: `.env.dev` or `.env.development`, `.env.prod` or
`.env.production`, `.env.staging`, `.env.stage` or `.env.stg`; keep one of them. The build says
which files it read:

```text
Defines read from .env, .env.dev.
```

When a key is given twice, the later of these wins: a flavor's `defines` in `Cargo.toml`,
`.env`, `.env.<flavor>`, a file given with `--define-from-file`, a value typed with `--define`.
Keep the files out of version control and commit a `.env.example` with the keys alone, and the
files' encrypted copies (see "Encrypted files" below).

A line of a `.env` file reads the way most `.env` tools read one:

```sh
API_URL=https://api.example.com      # spaces around the value are dropped
TITLE=My app # a comment              # a `#` after a space starts a comment
PATTERN='a#b $literal'                # single quotes: the text as written
WELCOME="Hello,\nworld"               # double quotes: \n, \" and \$ read
LICENSE="line one
line two"                             # and the value may run on several lines
IMAGES=${API_URL}/images              # $NAME or ${NAME}: a value given before
export DEBUG=true                     # `export ` is dropped
```

`$NAME` reads a key given earlier in the same file, or in a source read before it (a flavor's
`defines`, `.env` for `.env.<flavor>`); a key given nowhere reads as nothing, and `\$` is a
dollar sign. A line that is not `KEY=value`, or a quote that is not closed, stops the build with
the file and the line.

### Every value, typed

`#[frus::env]` reads them all at once into a struct, each field from the key of its name in
capitals:

```rust,ignore
#[frus::env]
pub struct Env {
    pub api_url: &'static str, // API_URL
    pub retries: u16,          // RETRIES
    #[default("false")]
    pub debug: bool,           // DEBUG, false when not given
    #[key("SENTRY")]
    pub sentry_dsn: Option<&'static str>, // SENTRY, None when not given
}

let url = Env::get().api_url;
const RETRIES: u16 = Env::RETRIES;
```

A field is a `&'static str`, a `String`, a `bool` (`true`, `false`, `1` or `0`), an integer, an
`f32` or an `f64`, or an `Option` of one. The build checks every key: one that is not given and
has no `#[default("…")]`, or a value that is not of the field's type, stops it with an error
that names the key:

```text
error[E0080]: evaluation panicked: frus::env: `RETRIES` is not given. Give it with a line
`RETRIES=…` in the project's `.env` (or `.env.<flavor>`), with `frus run --define RETRIES=…`
(or `frus build`), or in a flavor's `defines`; or write `#[default("…")]` on the field
```

A build that cargo starts on its own, without frus (an editor's test or run button,
rust-analyzer, a plain `cargo test`), has no values from frus: `#[frus::env]` then reads the
project's plain `.env` itself, and `.env.<flavor>` when `FRUS_FLAVOR` is set, with the same rules
as frus, and cargo builds again when one of them changes. The encrypted files and a flavor's
`defines` in `Cargo.toml` are frus's to read: give a key that only they hold through `frus run`,
`frus build` or `frus test`, which also reads `.env` and takes `--flavor`, `--define` and
`--define-from-file`.

`Env::get()` is the whole struct, made once. Every field but a `String` or a float is also a
constant named by its key (`Env::API_URL`), usable where a constant is. Read anything else, a
list or an address, as a `String` and parse it. `#[key("…")]` may hold small letters, as a key
of a `.env` file may (`#[key("apiUrl")]`); such a field is read from `Env::get()` alone.

### Obfuscated values

A value read this way is written into the binary in plain text, where `strings` or `grep`
finds it. `#[obfuscate]` on a text field (`&'static str`, `String`, or an `Option` of one), or
`#[frus::env(obfuscate)]` for every text field, stores it encrypted with a key made for each
build, and decrypts it the first time it is read:

```rust,ignore
#[frus::env(obfuscate)]
pub struct Env {
    pub api_url: &'static str, // hidden
    pub maps_key: String,      // hidden
    pub retries: u16,          // a number: still the constant Env::RETRIES
}
```

An obfuscated field is read from `Env::get()`: it has no constant, which would be plain bytes
wherever it is used. `FRUS_OBFUSCATION_SEED` makes the encryption the same from build to build,
for a reproducible build (see the hardening guide).

**This is obfuscation, not secrecy.** The key ships in the same binary as the value, because
the application must decrypt it to use it: anyone who runs the program with a debugger, reads
its memory or watches its connections sees the value. It keeps a key or an address from a
passive look at the package. A real secret belongs on a server, never in the application.

### The keys, listed and checked

```sh
frus env init
frus env check
frus env check --flavor prod --define-from-file "$RUNNER_TEMP/prod.env"
```

`frus env init` reads the `#[frus::env]` structs in `src/` and writes `.env.example`: every key
with no value, its type in a comment, the keys with a default or an `Option` commented out. The
keys of the `.env` files that no struct reads follow, with the files that give them, and a
project with no key yet gets examples to replace (`API_URL`, `API_KEY`, `DEBUG`). Above them, a
comment shows how a line reads. It adds `.env`, `.env.*`, `!.env.example`, `!.env.encrypted`
and `!.env.*.encrypted` to `.gitignore`. Run it again when the keys change; `frus create` writes
the same `.gitignore`.

`frus env check` gives each flavor the values its build would get, from the same sources in the
same order, and names every required key none of them gives and every value the build would
refuse:

```text
ok    flavor dev (from .env, .env.dev)
FAIL  flavor prod (from .env)
  RETRIES is not given (u16, no default)
```

It fails when there is one, so a step in CI finds a production key the release machine lacks
before a build starts. Without `--flavor` it checks every flavor of `Cargo.toml`, or the build
without a flavor when there is none. A field of type `usize` or `isize` is checked against the
32-bit targets (the web, 32-bit Android), where a larger number would not compile.

### A crate of every key

```sh
frus env build
frus env build --output-dir app-env
frus env build --all-flavors
frus env build --env-file .env.dev,.env.prod
```

`frus env build` writes a crate of the application's own, `packages/env`, that reads every key
of the `.env` files with no struct to write by hand, and adds it to the application's
`[dependencies]`:

```rust,ignore
let url: &str = env::get().api_url;            // API_URL, given by every build
let token: Option<&str> = env::get().token;    // TOKEN, which one flavor lacks
let same = env::value(env::Key::ApiUrl);       // by key: Option<&'static str>
for key in env::Key::ALL {
    println!("{} is given: {}", key.name(), env::value(key).is_some());
}
if env::flavor() == Some(env::Flavor::Dev) { /* … */ }
let name: Option<&str> = env::FLAVOR;          // the flavor built, by name
```

The keys are those of every flavor's build (the shared `.env`, the flavor's file, its `defines`
in `Cargo.toml`), or of the build without a flavor when the application declares none. A key
every build gives is a `&'static str`; one some flavor lacks is an `Option<&'static str>`, `None`
in that flavor. Each field is named after its key in small letters, `API_URL` and `apiUrl` alike
becoming `api_url`, and `Key` has a variant for each (`ApiUrl`). Two keys that would take the
same name, or that differ only in capitals, are an error to fix in the files.

The crate holds no value. It is a `#[frus::env(obfuscate)]` struct, so the build fills it from
the same sources as every other define, and stores each value encrypted in the binary (see
"Obfuscated values"). Commit it, and run `frus env build` again when a key comes or goes; a
value that changes needs nothing. `frus env check` says when the files hold a key the crate
does not read yet:

```text
note  SENTRY_DSN not in packages/env: run `frus env build` to read it from the code
```

The crate depends on frus the way the application does, with no default feature, so it adds
nothing to the build. `frus env build` writes again only a crate it wrote itself, and says when
a `.env.<name>` file belongs to no declared flavor, since no build reads it. It names each key
a flavor lacks, and writes `tests/keys.rs`, which `frus test` runs with the application's tests.
`--env-file` writes the crate for the flavors of the files named only (`.env.dev`,
`.env.development` and `.env.dev.encrypted` all name `dev`).

At a terminal, it then offers to encrypt the `.env` files (see "Encrypted files"); answer `y`
and give the password twice, or pass `--no-encrypt` not to be asked.

#### Every flavor in one binary

By default a binary holds the values of the flavor it was built as, and of no other: the
production build carries no development key. `frus env build --all-flavors` writes the crate
the other way, every flavor's values in the binary, and the application picks one as it runs:

```rust,ignore
let prod = env::Flavor::Prod.env();               // every value of prod
let url = prod.api_url;
for flavor in env::Flavor::ALL {
    println!("{}: {:?}", flavor.name(), flavor.env().value(env::Key::ApiUrl));
}
let built = env::get();                           // the flavor built with --flavor
```

Each flavor is a `#[frus::env(obfuscate, flavor = "…")]` struct, whose values `frus run`,
`frus build` and `frus test` read from that flavor's sources (its `defines`, `.env`,
`.env.<flavor>` or its encrypted copy), the flavor built getting the command line's too. Every
value is obfuscated as before. `env::get()` reads the flavor the application was built as, and
stops with a message saying so when it was built without one, rather than hand it another
flavor's values; read `env::Flavor::…env()` in such a build. The crate keeps the choice when it
is written again; `--one-flavor` goes back.

### Encrypted files

```sh
frus env encrypt                       # every .env file: .env.encrypted, .env.prod.encrypted, …
frus env encrypt .env.prod --password "$ENV_PASSWORD"
frus env decrypt                       # every .env*.encrypted file, back to its plain name
frus env decrypt .env.prod.encrypted --output prod.env --force
```

`frus env encrypt` writes beside each `.env` file an encrypted copy to commit, so the values
travel with the repository and only the password stays aside. The key is derived from the
password with PBKDF2-HMAC-SHA256 (600,000 rounds, a random salt), and each file is encrypted with
AES-256-GCM, which also detects a file that was changed. The password is at least 8 characters:
`--password`, else the `FRUS_ENV_PASSWORD` variable, else asked twice at the terminal without
being shown. The plain files stay. A password typed at the terminal that is wrong, too short or
not the same twice is asked again, three times in all.

A build reads `.env.prod.encrypted` when there is no `.env.prod`, in memory, with the password of
`FRUS_ENV_PASSWORD` or the one typed when asked (again, up to three times, when it is wrong; and
when the variable's, or an earlier file's, does not open this file); a release machine sets the
variable from its secrets and needs no plain file at all, and is never asked. When both are there, the build reads the plain file and
says the encrypted one was set aside, so an encrypted copy older than its file is never read by
mistake.

`frus env decrypt` writes the plain files back, and refuses to replace one that is there without
`--force`. Both commands write every file or none: a wrong password, or a file that is not
encrypted, stops them before the first is written. The files written by other tools in the same
format (a JSON object with `"version": "2"`, and the older one with no version) decrypt too.

## Flavors

A flavor is declared once, in the application's `Cargo.toml`:

```toml
[package.metadata.frus.flavors.dev]
app_name = "Tides dev"            # the name people see: Android's label, the installers'
application_id_suffix = ".dev"    # installs beside the other flavors on Android
resources = "flavors/dev/res"     # Android resources laid over res/: another icon
features = ["dev"]                # cargo features it turns on (default: the one of its name)

[package.metadata.frus.flavors.dev.defines]
API_URL = "https://dev.example.com"

[package.metadata.frus.flavors.prod]
```

```sh
frus run --flavor dev
frus build appbundle --flavor prod
```

Every key is optional; an empty table declares a flavor with nothing of its own. Another icon
for a flavor is `flavors/dev/res/mipmap-*/ic_launcher.png`, the same five files as in `res/`.

```rust
let banner = match frus::flavor() {
    Some("dev") => "DEV",
    Some("staging") => "STAGING",
    _ => "",
};
# let _ = banner;
```

`frus::flavor()` is `None` in a test, which does not start through `frus::main!`.

On Android, a flavor that changes the package (its id, name, resources) runs with restarts
instead of hot reload: the hot-reload engine builds its own package.

## The version

```sh
frus build appbundle --build-name 1.4.0 --build-number 23
```

| | default | Android | macOS | Windows installer | Linux `.deb` |
| --- | --- | --- | --- | --- | --- |
| `--build-name` | `version` in `Cargo.toml` | `versionName` | `CFBundleShortVersionString` | `DisplayVersion`, file version | `Version` |
| `--build-number` | the version's build metadata (`1.4.0+23`) | `versionCode` | `CFBundleVersion` | the file version's fourth number | after `+` |

Without a number, Android's version code is derived from the version as before
(`1 << 24 | major << 16 | minor << 8 | patch`). With `--split-per-abi`, each processor's
package adds its own thousand: `1000` for `armeabi-v7a`, `2000` for `arm64-v8a`, `3000` for
`x86`, `4000` for `x86_64`, so a device that runs two of them installs the 64-bit one.

```rust
if let Some(version) = frus::app_version() {
    frus::log::info!("{} build {:?}", version.name, version.number);
}
```

## What you ship

```sh
frus build apk                    # target/release/apk/<name>.apk
frus build apk --split-per-abi    # target/release/apk/<name>-arm64-v8a.apk, one per target
frus build appbundle              # target/release/apk/<name>.aab, for a store
frus build web
frus build desktop
frus build installer              # Windows: a setup program; Linux: a .deb; macOS: a .dmg
frus build installer --format msix # also msix (Windows), rpm or appimage (Linux)
```

**The App Bundle** is what Google Play takes. `frus` builds the libraries with cargo-apk as for
an APK, links the manifest and the resources with the SDK's `aapt2` in the form a bundle holds,
and makes the bundle with Google's `bundletool` (fetched the first time, about 30 MB; it runs on
the JDK the Android build uses). To try one on a phone before uploading it:

```sh
java -jar ~/.frus/tools/bundletool-all-1.18.3.jar build-apks --bundle=app.aab \
     --output=app.apks --ks=release.keystore --ks-pass=pass:… --connected-device
java -jar ~/.frus/tools/bundletool-all-1.18.3.jar install-apks --apks=app.apks
```

**One APK per processor** is smaller to download than one carrying every processor's library.
The manifest's `build_targets` say which.

**The installers** need no administrator to be made. `--format` picks another form than the
system's default:

- *Windows*: a setup program made with NSIS (the default; fetched the first time, about 2.5 MB).
  It installs for the current user into `%LOCALAPPDATA%\Programs`, adds a Start menu entry and
  an uninstaller to the system's list, and carries DirectX's fast shader compiler beside the
  program. `setup.exe /S` installs without a question.
- *Windows, `--format msix`*: an MSIX package, made with the Windows SDK's `makeappx` (the SDK's
  build tools are fetched the first time, about 22 MB, when no SDK is installed). A package
  must be signed (see below), and Windows installs it only once its certificate is trusted: a
  certificate bought from a certificate authority, or, for a test certificate, one placed in the
  machine's Trusted People by an administrator. An application that receives push messages through
  WNS adds `push_app_id` to `[package.metadata.frus.windows]`
  (see [Push messages](push.md#setting-it-up-on-windows-with-wns)).
- *Linux*: a `.deb` (the default) holding the program in `/usr/bin`, a desktop entry and the
  launcher icon. `sudo apt install ./<name>_<version>_amd64.deb`.
- *Linux, `--format rpm`*: the same files in an `.rpm`, made with `rpmbuild` (`sudo dnf install
  rpm-build`, or `sudo apt install rpm`).
- *Linux, `--format appimage`*: one file that runs on most distributions, made with
  `appimagetool` (fetched the first time).
- *macOS*: the `.app` in a disk image with a link to Applications.

On Windows, the program, the setup program and the MSIX package are signed when a certificate
is configured (see [Signing](#signing)); otherwise SmartScreen warns the first time. The disk
image is not signed: Gatekeeper warns.

## Signing

An APK and an App Bundle in release are signed with your key, found where cargo-apk finds it:

1. `CARGO_APK_RELEASE_KEYSTORE` and `CARGO_APK_RELEASE_KEYSTORE_PASSWORD` in the environment
   (what a CI job wants), or
2. the manifest:

```toml
[package.metadata.android.signing.release]
path = "release.keystore"          # relative to Cargo.toml, or absolute
keystore_password = "…"
```

Make the key once, and keep it out of version control (`.gitignore` skips `*.keystore`):

```sh
keytool -genkey -v -keystore release.keystore -alias upload \
        -keyalg RSA -keysize 2048 -validity 10000
```

The key's password is the keystore's. The bundle is signed with the first private key in the
keystore. A profile build is signed with `[package.metadata.android.signing.profile]` (or
`CARGO_APK_PROFILE_KEYSTORE`) when there is one, and with the debug key otherwise; `frus run
--release` falls back to the debug key too, since it only installs the package.

On Windows, `frus build installer` signs the program, the setup program and the MSIX package
with `signtool` (from the Windows SDK, or its build tools fetched the first time) when a
certificate is configured, in the environment or in the manifest:

```toml
[package.metadata.frus.windows.signing]
certificate = "signing.pfx"        # a certificate file, relative to Cargo.toml; or
# thumbprint = "7FB9…"             # a certificate of your store (Cert:\CurrentUser\My)
timestamp_url = "http://timestamp.digicert.com"   # so the signature outlives the certificate
# publisher = "CN=Example Ltd"     # the MSIX publisher; read from the certificate when absent
```

The variables are `FRUS_WINDOWS_CERTIFICATE`, `FRUS_WINDOWS_CERTIFICATE_THUMBPRINT`,
`FRUS_WINDOWS_TIMESTAMP_URL` and `FRUS_WINDOWS_PUBLISHER`. The certificate file's password is
read from `FRUS_WINDOWS_CERTIFICATE_PASSWORD` only, never from the manifest.
