# Milestone 1004: encrypted `.env` files

The `.env` files stay out of the repository, so every machine that builds the application
needs them from somewhere else, and a team passes them around by hand. An encrypted copy can be
committed instead: the values travel with the code, and only one password stays aside.

## Objective

- `frus env encrypt` writes an encrypted copy beside each `.env` file; `frus env decrypt`
  writes the plain files back.
- A build reads an encrypted file in memory when its plain file is absent, so a release machine
  needs the password and nothing else.
- Files of the same format written by other tools decrypt, and the files written here decrypt
  there.

## The format

A JSON object, one per file:

```json
{"version":"2","kdf":"pbkdf2-hmac-sha256","iterations":600000,"cipher":"aes-256-gcm",
 "salt":"<16 bytes, base64>","iv":"<12 bytes, base64>","data":"<ciphertext and 16-byte tag>"}
```

- The key is PBKDF2-HMAC-SHA256 of the password, 600,000 rounds (the current OWASP figure),
  with a random salt. AES-256-GCM encrypts and authenticates, so a changed file or a wrong
  password is told apart from a good one, never decrypted into noise.
- One salt for all the files of a run, so the key is derived once; a nonce for each file.
- `iterations` is read, up to 10,000,000, so the rounds can grow without a new version, and a
  file cannot make the command spin forever.
- The older format (`"version": "1.0"` or none) still decrypts: the key is the SHA-256 of the
  password followed by the salt's base64 text, and the data AES-256 in counter mode with PKCS7
  padding. It has no authentication, so a wrong password shows as bad padding or text that is
  not UTF-8. Nothing writes it any more.

Checked against the other tool's files: its version 2 and version 1 files decrypt here, and a
file written here decrypts there, with non-ASCII text.

## The commands

- `frus env encrypt [<file>…] [--password <p>] [--output <path>]`. Without files: `.env` and
  every `.env.<name>`, leaving out the templates and copies (`example`, `sample`, `template`,
  `decrypted`, `encrypted` in the name). The plain files stay. `--output` names the output of
  one file.
- `frus env decrypt [<file>…] [--password <p>] [--output <path>] [--force]`. Without files:
  every `.env*.encrypted`. It refuses to replace a file that is there without `--force`, and
  checks every output before decrypting.
- Both write every file or none: all are encrypted or decrypted in memory first.
- The password is `--password`, else `FRUS_ENV_PASSWORD`, else asked at the terminal without
  echo (twice to encrypt). At least 8 characters. Echo is turned off with the console mode on
  Windows and `stty -echo` on Unix, and turned back on after.
- Both add to `.gitignore` what keeps the plain files out and the copies in:
  `!.env.encrypted` and `!.env.*.encrypted` after `.env.*`. `frus env init` does too, and
  `frus create`'s template carries the lines.

## In a build

`variant::env_files` looks, for each slot (`.env`, then the flavor's names), at the plain files
and their `.encrypted` copies. The plain file wins; when both are there the build says the
copy was set aside, so a copy older than its file is never read without a word. An encrypted
file is decrypted in memory by `env_crypto::decrypt_for_build`, with `FRUS_ENV_PASSWORD` or the
password typed once per run; with neither and no terminal, the error says to set the variable.
A password is kept for the run only once it opened a file.

## Alternatives weighed

- **age or GPG.** Stronger key handling, but another program to install on every machine and
  CI runner, and files no other `.env` tool reads. A password and a standard construction keep
  the command self-contained.
- **Argon2.** A better password hash, but the files must stay readable by the existing tool,
  which uses PBKDF2.
- **Decrypting to disk before a build.** Leaves the plain values on the release machine; the
  build reads them in memory instead.

## Dependencies

`aes-gcm`, `aes` and `ctr` (the older format), `pbkdf2`, `sha2`, `getrandom` and `base64`,
all RustCrypto or as widely used, each justified in `crates/frus-cli/Cargo.toml`.

## Tests

`env_crypto`: a round trip, a wrong password and a flipped bit refused, short passwords, files
that are not encrypted, too many rounds, another cipher, and the RFC 7914 PBKDF2-SHA256 vector.
`env::tests::encrypted_copies_are_written_and_read_back`: the commands, the plain file
preferred and the copy read when it is gone, `--force`, all-or-nothing on a wrong password,
`--output`. The command line in `main.rs`.
