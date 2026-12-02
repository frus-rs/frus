# Milestone 881 — Plugins: enums that carry data, and flattened fields

Part of #216. J864's declaration mapped a plugin's structs and its enums of plain variants to
every language, and refused the rest by name: an enum whose variants carry data, `#[serde(tag)]`,
`#[serde(flatten)]`. Those are ordinary Rust types (an event that is one of several shapes, a
record with a few known fields and any number of others), so a plugin had to reshape its API
for the other sides. This milestone maps them.

## Objective

A plugin declares the types it would write anyway:

```rust
pub enum Shape { Point, Circle(f64), Pair(i32, String), Rect { w: u16, h: u16 } }

#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event { Start, Moved { x: f64 }, Wrapped(Meta) }

#[serde(tag = "t", content = "c")]
pub enum Msg { Ping, Text(String), Two(u8, u8), Named { n: u8 } }

pub struct Page { title: String, #[serde(flatten)] meta: Meta, #[serde(flatten)] rest: HashMap<String, i64> }
```

and `frus plugins stubs` gives each native side types that read and write exactly what `serde`
writes.

## Design

### The wire: what `serde` writes

Nothing changes on the Rust side: the macro's code passes the plugin's own `serde` types to the
codec, which already wrote a variant carrying data as a map of one entry and read maps through
`deserialize_any` (what `tag` and `flatten` need). A test of `frus-shell`'s codec now pins the
forms of each tagging and of flattened fields:

| Rust | Wire |
| --- | --- |
| `Shape::Point` | `"Point"` |
| `Shape::Circle(2.5)` | `{"Circle": 2.5}` |
| `Shape::Pair(-1, 7)` | `{"Pair": [-1, 7]}` |
| `Shape::Rect { w: 3, h: 4 }` | `{"Rect": {"w": 3, "h": 4}}` |
| `Event::Moved { x: 1.5 }` (`tag = "kind"`) | `{"kind": "moved", "x": 1.5}` |
| `Event::Wrapped(Meta { author })` | `{"kind": "wrapped", "author": "ann"}` |
| `Msg::Two(1, 2)` (`tag = "t", content = "c"`) | `{"t": "Two", "c": [1, 2]}` |
| `Msg::Ping` | `{"t": "Ping"}` |
| `Page { title, meta, rest }` (`flatten`) | `{"title": "T", "author": "ann", "views": 3}` |

### Reading the declaration (`types.rs`)

An enum is an `EnumDef` with a `Tagging` (`External`, `Internal { tag }`, `Adjacent { tag,
content }`) and variants whose `VariantData` is `Unit`, `Newtype(Shape)`, `Tuple(Vec<Shape>)`
or `Struct(Vec<Field>)`. An enum of plain variants tagged the default way stays what it was
(`is_plain`): a Java `enum`, a Swift `enum: String`, a union of strings, so no stub written
before this milestone changes. A field has `flatten`.

Followed: `rename`, `rename_all` (on variants), `rename_all_fields` (the enum's rule for every
struct variant's fields) and a struct variant's own `rename_all`, `default` on a variant's
fields. Refused, each with its reason: `untagged` (no other side could tell its variants
apart), a tuple variant under `tag` alone (serde itself writes the name beside the fields),
a newtype variant under `tag` alone holding anything but a struct or a map, a field named like
the tag, `content` without `tag`, an empty tuple variant, `flatten` on anything but a struct or
a text-keyed map, two flattened maps, `tag` on a struct, and, once every type is known, a
flattened enum, a flattened struct that flattens a map itself (only the outer struct can take
the entries no field does), and a variant named like its enum (Java would nest a class in one
of the same name). `transparent`, `from`/`into`, custom serializers stay refused.

### Java

An enum carrying data is an abstract static class named after it, with a private constructor
and a final class per variant nested in it (`Shape.Circle extends Shape`), so the set of
variants is closed. A variant's values are `value` (one) or `value0`, `value1`... (several);
a struct variant's are its fields. Each has the no-argument and the all-fields constructors and
a `toString` (`Shape.Pair(-1, x)`, `Shape.Rect {w=3, label=null}`), and `wire()` gives its name
on the wire. Inside the enum's class every type is spelt in full (`java.lang.String`,
`Shapes.Meta`): a variant named `String` or `Meta` would hide the other there.

`encodeShape` tests each variant class and writes its form; `decodeShape` finds the variant's
name (a string or a one-entry map; the tag's entry; the tag and the content) and decodes the
data, a codec error naming where for an unknown name, a map of two entries or a tuple of the
wrong length. A flattened struct's entries are merged into the outer map, and read back from
the whole map (a struct's decoder ignores the entries that are not its own); a flattened map
takes every key that no field, flattened structs' included, and no tag reads.

### Swift

A case per variant, its values associated (labelled for a struct variant's fields:
`case rect(w: Int, label: String?)`); `indirect` when any case has a value, so a variant may
hold its own enum. The converters switch over the cases. A struct with a flattened field is
built as a `var` dictionary the flattened entries are merged into; its decoder gathers a
flattened map first, then calls the memberwise initializer as before. A struct without one is
written exactly as before.

### TypeScript

An enum carrying data is a union of the variants' wire forms (`"Point" | { Circle: number } |
{ Pair: [number, string] } | { kind: "moved"; x: number } | ({ kind: "wrapped" } & Meta)`), so
a `// @ts-check` script is checked against the exact shapes. A struct flattening another
`extends` it; a flattened map adds `[key: string]: unknown`.

## Alternatives weighed

- **Keep refusing, and document the reshaping.** Every plugin with an event of several kinds
  would carry a struct of options and a kind string; the Rust side would lose its enum. The
  cost of mapping is in one generator per language, once.
- **Java: one class with a `kind` field and every variant's fields, null when unused.** Simple
  to generate, but a handler could read a `Circle`'s `w`; nested subclasses make each variant's
  data its own, and `instanceof` (or a `switch` on `wire()`) is how Java code tells them apart.
  Java 17's sealed classes and records would say it better, but the plugin runtime compiles
  with `--release 8`.
- **Swift: a struct per variant, as in Java.** Swift's enums with associated values are what a
  Swift developer writes for this, and `switch` checks every case is handled.
- **`untagged`, decoded by trying each variant in turn** (as `serde` does). The other sides
  would have to replicate `serde`'s order and its notion of fitting; a value two variants
  both read would decode differently on each side. Refused, with the fix named (`tag`).

## Tests

`frus-cli`:

- `declare::types`: each kind of variant, each tagging, `rename_all_fields` and a variant's own
  `rename_all`, flattened fields; every refusal above, by its message.
- `declare::tests::a_mistake_is_named_with_its_place`: the refusals that need every type
  (a flattened enum, a tag-only newtype of an enum, a nested flattened map, a variant named
  like its enum, two fields of a struct variant spelt alike).
- `declare::tests::variants_carrying_data_and_flattened_fields_reach_every_side`: what each
  stub holds for the declaration `Shapes` (classes, cases, unions, the merge of a flattened
  struct and the keys a flattened map leaves).
- `declare::tests::the_java_stub_reads_and_writes_what_serde_writes`: the Java stub compiled
  with the runtime and a handler that echoes, then run: sixteen calls send the wire forms above
  as Java maps; each is decoded into its class (`got Shape.Pair(-1, x)`) and answered back
  exactly as it came (`{Pair=[-1, x]}`, `{kind=wrapped, author=ann}`, `{title=T, author=ann,
  views=3}`); an unknown name, a two-entry map and a short tuple are codec errors naming where;
  a field the Rust side may leave out reads as null.
- `declare::tests::on_a_mac_the_swift_stub_of_data_enums_type_checks`: the Swift stub and a
  handler that builds and matches cases, type-checked (CI's macOS job).
- `create`: the plugin template's stubs are still what its declaration gives, byte for byte.

`frus-shell`: `plugin::serde_value::tests::tagged_enums_and_flattened_fields_have_the_forms_the_other_sides_read`
pins the table above and reads each form back through the wire.

## What is left

- The Swift stub is type-checked on CI's Mac, never run in a program (as for J864's).
- `untagged` stays refused, and so does flattening an enum.
