# Milestone 1010: `.env` files read like every other `.env` tool reads them

J965 read the project's `.env` files with the rules of `--define-from-file`: `KEY=value`, a `#`
line a comment, the quotes around a value dropped. Files written for other tools use more than
that: quotes that keep a `#`, escapes, values over several lines, `$NAME`. Read with the old
rules, such a file gave a wrong value without a word. This milestone reads them as those tools
do, and fixes two smaller gaps found on the way.

## Objective

- A `.env` file gives the values another `.env` tool would give from it, or stops the build
  with the file and the line.
- `.env.stage` and `.env.stg` are read for a flavor named `staging`, as `.env.development` is
  for `dev`.
- `frus env check` refuses a `usize` or `isize` value the 32-bit targets cannot hold.

## The rules

`variant::defines_from_env` reads a file line by line:

- A byte order mark is dropped. Blank lines and lines starting with `#` are skipped.
- `export ` (or `export` and a tab) before the key is dropped, so a file a shell sources reads
  too.
- A line with no `=` is an error: `line 3: KEY=VALUE expected`.
- **Single quotes** keep the text as written; `\'` is a quote.
- **Double quotes** read `\n` as a line break, `\"` as a quote and `\$` as a dollar sign, and
  `$NAME` or `${NAME}` as a value. The value may run over the following lines until the closing
  quote. A quote that never closes is an error naming the key.
- After a closing quote only a comment may follow; anything else is an error.
- **Without quotes**, a `#` at the start of the value or after a space starts a comment
  (`URL=https://a#b` keeps its `#`), the value is trimmed, and `$NAME` is read.
- `$NAME` reads the same file's value first (the first one, as the file reads), then the value
  given before the file: a flavor's `defines` for `.env`, those and `.env` for `.env.<flavor>`.
  A name given nowhere reads as nothing, as in a shell.
- When a key is given twice in one file, the first counts, as the other tools do.

`read_define_file` now takes what was given before it, so `--define-from-file` reads `$NAME`
from the `.env` files too.

## Alternatives weighed

- **A crate** (`dotenvy`). It reads the same rules, but its interpolation reads the process
  environment, which a build must not depend on: two machines would build different values
  from the same files. The CLI also keeps its dependencies few and justified, and the
  parser is a few short functions.
- **Reading the process environment for `$NAME`**, as shells do. Refused for the same
  reason: what the build gives must come from the project's files and the command line.

## The other two

- **`staging`, `stage`, `stg`.** `variant::FLAVOR_FILE_ALIASES` holds the groups of names a
  flavor's file may take; `flavor_spellings` gives a flavor's. Two files of one group present
  at once is an error, as for `.env.dev` and `.env.development`.
- **Pointer-sized numbers.** `frus env check` judged a `usize` against the 64-bit range, so a
  value above `u32::MAX` passed and then failed to compile for the web or 32-bit Android. It
  now uses the 32-bit range for `usize` and `isize`, and says why.

## Tests

`env_files_read_like_dotenv`, `a_mistyped_env_file_is_an_error_naming_its_line`,
`a_file_reads_the_values_given_before_it`, `staging_has_three_spellings` (variant.rs), and the
pointer-sized cases in `values_are_judged_as_the_macro_judges_them` (env.rs).
