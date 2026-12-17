# Milestone 935: picking a contact

Audit item T-40 (contacts). A frus application could not take a contact from the person: not a
number to invite, an address to send a gift to, or an email to share with. The only way was to
call the platform by hand.

## API

`frus::contacts`, in frus-shell:

```rust
use frus::contacts::{self, Field};

if let Some(friend) = contacts::pick(&[Field::Name, Field::Phone]).await? {
    println!("{:?} {:?}", friend.name, friend.phones);
}
```

- `pick(&fields).await` opens the system's picker. It answers `Ok(Some(Contact))`, or
  `Ok(None)` when the person backed out. Asking for no field asks for the name.
- `Field` is one of `Name`, `Phone`, `Email` or `Address`.
- `Contact` holds `name`, `phones`, `emails` and `addresses` (each address one formatted text),
  and only the fields asked for: whatever the platform hands over beyond them is dropped.
- `ContactsError` is one of `Unsupported`, `Busy` (a picker is already open) or `Failed(why)`.
- `is_supported()` says whether the platform has a picker.

**A picker, not the address book.** Reading the whole address book needs a permission most
people refuse and most applications do not need. The system's picker hands over only the
entry the person chose, and needs no permission. A permission-based contacts API can come
later; it would sit beside this one, not replace it.

**One picker at a time.** The answer comes back through a global slot. A second `pick` while
one is open answers `Busy` at once. Dropping the future lets go of the slot, and a late answer
is then dropped.

## Per platform

- **Android**: `FrusContacts.java` in the bundled dex.
  - **Opening.** `ACTION_PICK`, started from a fragment with no view, as the "process text"
    actions are (J829): a NativeActivity cannot override `onActivityResult`, but a fragment it
    holds can. The saved fragments are taken out of the activity's state, since the class
    lives in a dex the application's loader cannot see.
  - **What is listed.** The narrowest list that gives the fields, because the picked entry
    comes with a grant to read that entry only:
    - phone numbers alone (with or without the name) list `Phone.CONTENT_URI`, and the number
      and its contact's name come back;
    - email addresses alone list `Email.CONTENT_URI`, the same way;
    - anything else lists whole contacts. The name comes back; the numbers, email and postal
      addresses are read from `ContactsContract.Data` only when the application holds
      `READ_CONTACTS`, since the grant does not reach them.
  - **Reading.** The entry is read off the main thread and handed to `nativePicked` as tagged
    values (`n:`, `p:`, `e:`, `a:`), which Rust parses (blank and repeated values dropped).
  - The intent is not resolved before it starts: since Android 11 an application sees only the
    packages its manifest queries. A device without a contacts application answers `Failed`.
  - The log line of a pick holds counts only: a contact is the person's own.
- **The web**: the Contact Picker API's `navigator.contacts.select`, reached through
  `js_sys::Reflect` (`web-sys` keeps it behind its unstable-API flag). Only Chrome on Android has
  it. The properties asked are cut to the ones `getProperties()` offers, since asking for
  another throws. A `ContactAddress` becomes one text: its lines, then city, region, postal
  code and country. `InvalidStateError` (a picker already open) maps to `Busy`.
- **iOS, desktop**: `Unsupported`. iOS's `CNContactPickerViewController` needs a Mac. Windows'
  `ContactPicker` reaches only the People application's contacts, which few desktops hold.

## Checked

- **Unit tests:** which list each set of fields opens; tagged values parsed into a contact;
  only the fields asked for kept; the slot answering its waiter, refusing a second picker,
  failing and letting go when the picker cannot open, and letting go when the future is dropped;
  `Unsupported` off Android and the web.
- **Lint:** clippy on Linux, wasm and Android; rustdoc; the guide's example.
- **The phone (EMUI 10, API 29)**, through a temporary pick loop in frus-hello, the log holding
  counts only:
  - `is_supported()` is true, and the contacts application's `ContactSelectionActivity` opens;
  - asking for a name and a number, then backing out, answers `None`;
  - asking for an email lists email addresses; picking one answers one email and no name (not
    asked), with no permission;
  - asking for a name, numbers and emails lists whole contacts; picking one answers its name
    only, since the application holds no `READ_CONTACTS`;
  - the activity comes back to frus each time.
- **Still to do:** a number picked from the number list, a whole contact with `READ_CONTACTS`
  granted, and the picker in Chrome on Android.
