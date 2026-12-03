# Milestone 885 — Plugins: untagged enums, and enums flattened into a struct

Part of #216. J881 mapped enums whose variants carry data, in the three taggings of `serde`
that write a variant's name, and fields marked `flatten` that hold a struct or a map. It
refused two forms by name: `#[serde(untagged)]`, and an enum marked `flatten`. Both are common
in APIs that follow a JSON format someone else defined (a value that is a number or a string, a
setting whose kind is one of its keys). This milestone maps them.

## What `serde` writes

Read from `serde_json` and pinned again against frus's codec by a test of `frus-shell`:

| Rust | Wire |
| --- | --- |
| `#[serde(untagged)] Reading::Nothing` | `null` |
| `Reading::Number(2.5)`, `Word("w")`, `Pair(1, 2)` | `2.5`, `"w"`, `[1, 2]` |
| `Reading::Point { x: 1.5, label: None }` | `{"x": 1.5, "label": null}` |
| `Setting { name, #[flatten] mode: Mode::Off }` | `{"name": "a", "Off": null}` |
| `Setting { name, mode: Mode::Range(1, 2) }` | `{"name": "a", "Range": [1, 2]}` |
| `Tagged { id, #[flatten] kind: Kind::B { b: 2 } }` (`tag = "kind"`) | `{"id": 1, "kind": "B", "b": 2}` |

Reading back, `serde` tries an untagged enum's variants in the order declared and keeps the
first that reads the value (`3` is `Number(3.0)`; `{"x": 1.5}` is a `Point` whose `label` is
missing, so `None`; `true` is no variant). A flattened enum of the default tagging is found by
the first key of the map that names one of its variants. A flattened untagged enum fails in
`serde` itself unless every variant is a map ("can only flatten structs and maps").

## Design

`Tagging::Untagged` joins the three taggings. The reader accepts `untagged` on an enum, refuses
it with `tag` or `content`, and refuses an untagged variant among tagged ones (`serde`'s
`#[serde(untagged)]` on a variant), which the other sides do not follow.

**Encoding** an untagged variant writes its data alone: `null`, the value, the list, the map.

**Decoding** tries the variants in the order declared, as `serde` does: a unit variant reads
null; a newtype its value's decoder; a tuple a list of its length; a struct a map, its fields
read as they are elsewhere (a field missing and not optional fails the variant, a field the
Rust side may leave out reads its default). Java wraps each attempt in a `try`, Swift in
`try?`; the first that reads wins, and no variant is a codec error naming where. The other sides
do not check an integer's width, so `300` reads as a `u8` variant there where `serde` would move
on to the next; the guide says so.

**A flattened enum** lends its entries to the outer map:

- tagged with `tag` (and `content`), its form is a map already: merged in, and read back by its
  own decoder from the whole map, which reads its tag (and content) and ignores the rest;
- tagged the default way, its one entry: `{"Level": 3}` merged in, and a unit variant (whose form
  alone is the string `"Off"`) written as the key `"Off"` holding null, as `serde` writes it.
  Read back, the first of its variants' names that is a key of the map is handed to its decoder
  as the enum alone is written (the name for null, a map of that one entry otherwise); none is a
  codec error, "no key names a Mode".

Refused, once every type is known: a flattened untagged enum (no key of its own), two flattened
enums in one map, its own or through a flattened struct (their keys would mix), and a flattened
enum beside a flattened map (the map would take the enum's keys).

**TypeScript**: an untagged variant is its data's type (`null | number | string | [number,
number] | { x: number; label?: string | null }`). A struct that flattens an enum, itself or
through a struct it flattens, is a `type` intersecting its fields with the enum's forms, not an
`interface` (an interface cannot extend a union); a default-tagged enum's forms are its entries
there (`{ Off: null } | { Level: number } | …`).

## Alternatives weighed

- **Keep refusing untagged enums.** J881 did, because the sides could disagree on which variant
  reads a value. Following `serde`'s own rule (the first variant in order) makes them agree on
  every value a side writes for a variant; only values no side writes (an integer out of a
  narrow type's range) can differ, and that is documented.
- **Untagged: pick a variant by the value's kind** (a number is the first numeric variant...).
  Simpler code, but a different rule from `serde`'s, which tries the variants in order, struct
  variants by their fields.
- **Allow a flattened map beside a flattened enum, the map taking what the enum leaves.** Which
  keys an enum takes depends on the variant (an internally tagged struct variant's fields), so the
  map's contents would depend on the value. Refused, with the reason.

## Tests

`frus-cli`:

- `declare::types`: an untagged enum read with its variants in order; `untagged` with `tag`, and
  an untagged variant among tagged ones, refused.
- `declare::tests::a_mistake_is_named_with_its_place`: a flattened untagged enum, two flattened
  enums, a flattened enum beside a flattened map (directly and through a flattened struct).
- `declare::tests::untagged_and_flattened_enums_reach_every_side`: what each stub holds.
- `declare::tests::the_java_stub_reads_untagged_and_flattened_enums_as_serde_does`: the Java stub
  compiled and run on fifteen calls sending the forms above; each is read as the variant `serde`
  reads (`3` is `Reading.Number(3.0)`, `{x=1.5}` a `Point` with no label) and answered back as
  it came; `true` and a setting with no variant's key are codec errors naming where.
- `declare::tests::on_a_mac_the_swift_stub_of_untagged_enums_type_checks` (CI's macOS job).

`frus-shell`: `plugin::serde_value::tests::untagged_and_flattened_enums_have_the_forms_the_other_sides_read`.

## What is left

- An untagged variant whose integers must fit a narrow type is not told apart by width on the
  other sides.
- The Swift stub is type-checked on CI's Mac, not run in a program.
