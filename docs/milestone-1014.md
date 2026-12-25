# Milestone 1014: a mistyped `.env` password is asked again

Trying J1013's crate, a person typed the password of `.env.prod.encrypted` wrong and the build
stopped: `the password is wrong, or the file was changed`, the whole command to run again.
The same held for `frus env decrypt`, and for `frus env encrypt` when the confirmation differed.

## Objective

- A password typed at the terminal is asked again when it is the password's fault: wrong, too
  short, not the same twice. Three attempts in all, as most tools that ask one allow.
- What is not the password's fault (a file that is not encrypted, a file that cannot be read)
  still ends the command at once.
- Without a terminal (CI, an editor's runs), nothing changes: `--password` and
  `FRUS_ENV_PASSWORD` are used once, and nothing is asked.

## Design

- **One loop.** `env_crypto::ask_until(prompt, try_it)` asks, hands the password to `try_it`,
  and asks again while `try_it` answers that the password is at fault, saying why and how many
  tries are left. The reading is a parameter of the inner `ask_until_with`, so a test drives the
  loop with written answers.
- **Telling the password's fault apart.** A wrong password is `env_crypto::WRONG`, the one text
  both formats' decryption gives. `frus env decrypt` tries every file with the password before
  it writes one, so a password that opens the first file and not the second is asked again
  too, and nothing is written in between.
- **A build.** It tries the password that opened an earlier file of the run, else the
  variable's; when that one does not open this file and a person is at the terminal, it says
  so and asks for this file's, where it stopped before. A typed password is kept once it
  opens a file, as before.

## Verified

- A test answers `typo`, `tpyo`, `right`: the third is taken, three questions asked. Four wrong
  answers: the error after the third, no fourth question. A fatal error: one question.
- The `frus env` tests (encryption, decryption with a short or wrong given password) pass.
