# Milestone 894 — Form autovalidate: when an error is shown

The stability audit listed "Form autovalidate-on-interaction + FormField save/reset" among the T-55
residuals. In the reference these are properties of a *stateful* `Form`/`FormField` tree. frus's
[`Form`](../crates/frus-widgets/src/form.rs) is deliberately **pure** — validity is a function of the
state, the application owns the values, and `Form::error` feeds a `TextField`'s `error(...)`. So:

- **FormField `save`/`reset`** has no counterpart to add: the application holds the field values in
  its own state, so saving is reading them and resetting is restoring them — there is no framework
  object to save or reset.
- **Autovalidate** is real, but in a pure model it is not about *whether* validity is computed (it
  always is) — it is about *when an error is shown*. Showing every error the instant a blank form
  appears is the problem `AutovalidateMode` solves, and that maps cleanly onto the pure report.

## Design

A new [`AutovalidateMode`] — `OnSubmit` (default), `Always`, `OnInteraction` — and three builder
methods that configure **display** without touching validity:

- `autovalidate(mode)` — when errors are shown.
- `submitted(bool)` — the application sets this once a submit was attempted with the form invalid;
  it reveals every error from then on.
- `interacted(keys)` — the fields the reader has touched (the application tracks these from a
  field's `on_change`/`on_focus`); under `OnInteraction` a field's error shows once it is here.

And three gated accessors, the counterparts of the existing ones, for what the UI shows:
`visible_error(key)`, `visible_errors()`, `first_visible_invalid()`. The ungated `is_valid`,
`error`, `errors` and `first_invalid` are unchanged — they remain the true validity, for gating a
submit button and for logic — so nothing that uses them today changes.

The gate is one function: `Always` shows everything; `OnSubmit` shows nothing until `submitted`;
`OnInteraction` shows a field once it is interacted with, or everything once submitted.

## Testing

Three tests over the pure report: `OnSubmit` keeps a fresh invalid form quiet (`is_valid` and
`error` still report the truth) and reveals all on submit; `Always` shows every error at once;
`OnInteraction` shows only the touched field — and `first_visible_invalid` is the first *shown* one,
not the first invalid — then reveals the rest on submit.

The remaining T-55 residuals (`Flow`, `TwoDimensionalScrollView`) are left for later.
